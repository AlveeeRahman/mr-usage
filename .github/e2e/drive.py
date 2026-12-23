"""End-to-end check of the real app on Linux, driven through tauri-driver.

Usage: python3 -I e2e/drive.py <output-dir> <path-to-built-app>
Needs: tauri-driver listening on 127.0.0.1:4444 (with WebKitWebDriver), a
display, a running unlocked Secret Service, and `secret-tool`. Standard
library only. The key below is random and is not a real SerpApi key; the
vendor either rejects it (401) or is unreachable, and both paths must end in
an on-card error that does not contain the key.
"""
import base64, json, os, signal, subprocess, sys, time, urllib.request

OUT = sys.argv[1]
APP = sys.argv[2]
KEY = "e2e0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0"
BASE = "http://127.0.0.1:4444"
results = []

def req(method, path, body=None):
    data = json.dumps(body).encode() if body is not None else None
    r = urllib.request.Request(BASE + path, data=data, method=method, headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(r, timeout=60) as resp:
        return json.loads(resp.read() or b"{}").get("value")

def check(name, ok, detail=""):
    results.append((name, bool(ok), detail))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if detail else ""), flush=True)

def secret_search():
    p = subprocess.run(["secret-tool", "search", "--all", "service", "mr-usage"], capture_output=True, text=True)
    return p.stdout + p.stderr

def store(account, value):
    subprocess.run(["secret-tool", "store", "--label=mr-usage e2e", "service", "mr-usage", "username", account],
                   input=value, text=True, check=True)

def stored(account):
    p = subprocess.run(["secret-tool", "lookup", "service", "mr-usage", "username", account], capture_output=True, text=True)
    return p.returncode == 0 and p.stdout != ""

def signal_keyring(sig):
    found = subprocess.run(["pgrep", "-f", "gnome-keyring-daemon"], capture_output=True, text=True).stdout.split()
    for pid in found: os.kill(int(pid), sig)
    return found

def new_session(attempts=3):
    """Launch the app under WebDriver. A cold machine can take longer than the
    driver's own startup wait, so one or two retries are normal."""
    for i in range(attempts):
        try:
            return req("POST", "/session", {"capabilities": {"alwaysMatch": {"tauri:options": {"application": APP}}}})["sessionId"]
        except Exception as e:
            print(f"session attempt {i + 1} failed: {e}", flush=True)
            if i == attempts - 1: raise
            time.sleep(5)

# What an update from 1.0 finds: the keys of the providers that have left since,
# and their ids in every list of the settings file.
LEFT = {"elicit": "Elicit", "ibmquantum": "IBM Quantum", "mangools": "Mangools", "xai": "xAI"}
SETTINGS = os.path.join(os.environ["XDG_CONFIG_HOME"], "io.github.alveeerahman.mr-usage", "settings.json")
os.makedirs(os.path.dirname(SETTINGS), exist_ok=True)
with open(SETTINGS, "w") as f:
    json.dump({"pollIntervalSecs": 900, "enabled": [*LEFT, "deepseek"], "theme": "system", "pinned": [*LEFT, "deepseek"],
               "collapsed": [*LEFT], "view": "all", "providerConfig": {"xai": "old-team", "ibmquantum": "crn:v1:old", "deepgram": "project-1"}}, f)
for left in LEFT: store(left, "retired-e2e-0123456789")
store("e2e-bystander", "bystander-e2e-0123456789")
check("the old keys are in the OS keystore before the start", all(map(stored, LEFT)))

sid = new_session()
js = lambda script, *args: req("POST", f"/session/{sid}/execute/sync", {"script": script, "args": list(args)})
def shot(name):
    png = req("GET", f"/session/{sid}/screenshot")
    open(os.path.join(OUT, name), "wb").write(base64.b64decode(png))
def el(css):
    v = req("POST", f"/session/{sid}/element", {"using": "css selector", "value": css})
    return list(v.values())[0]
def wait_for(script, timeout=30):
    end = time.time() + timeout
    while time.time() < end:
        v = js(script)
        if v: return v
        time.sleep(0.5)
    return None

def click(selector, label=None):
    """Press the visible control that matches, by its words when given."""
    return js("const b=[...document.querySelectorAll(arguments[0])].find(b=>b.checkVisibility()&&(!arguments[1]||b.textContent.trim()===arguments[1])); b?.click(); return !!b", selector, label)
def type_in(selector, text):
    req("POST", f"/session/{sid}/element/{el(selector)}/value", {"text": text})
def press(key):
    req("POST", f"/session/{sid}/actions", {"actions": [{"type": "key", "id": "k", "actions": [{"type": "keyDown", "value": key}, {"type": "keyUp", "value": key}]}]})
ENTER, ESCAPE = "\ue007", "\ue00c"

def open_provider(name, title):
    """Add a provider: search for it, take the first match, land on the key step."""
    click("#open-add")
    wait_for("return document.querySelector('#add').open && document.activeElement.id==='add-search'", 10)
    type_in("#add-search", name)
    time.sleep(0.5)
    press(ENTER)
    return wait_for(f"return document.querySelector('#add .step h3')?.textContent==={json.dumps(title)} && !!document.querySelector('#add-key')", 10)
def close_sheet(name):
    press(ESCAPE)
    return wait_for(f"return !document.querySelector('#{name}').open", 10)

try:
    ready = wait_for("return document.querySelector('.first-run') !== null", 30)
    check("the first screen shows, and no tour for a settings file in use", ready and not js("return document.querySelector('#tour').open"))
    footer = js("return document.getElementById('footer').textContent")
    check("footer names the keystore", "Secret Service" in (footer or ""), footer)
    check("no inline style attributes in the DOM", js("return document.querySelectorAll('[style]').length") == 0)
    check("window.__TAURI__ global is absent", js("return typeof window.__TAURI__") == "undefined")
    shot("01-empty.png")
    end = time.time() + 20
    while any(map(stored, LEFT)) and time.time() < end: time.sleep(0.5)
    check("the start removes the old keys from the OS keystore", not any(map(stored, LEFT)))
    check("the start leaves other entries alone", stored("e2e-bystander"))

    click("#tab-all")
    n = wait_for("return document.querySelectorAll('#view .row').length", 10)
    check("IPC works under connect-src 'none' (providers listed)", (n or 0) >= 9, f"{n} providers")
    check("the search bar counts the same providers", str(n) in js("return document.querySelector('#search').placeholder"))
    for left in LEFT.values():
        check(f"{left} is not offered", not js("return [...document.querySelectorAll('#view .row-name')].some(r=>r.textContent.startsWith(arguments[0]))", left))
    type_in("#search", "serpapy")
    found = wait_for("return document.querySelector('#matches [role=option] .match-name span')?.textContent", 10)
    check("the search bar forgives a typo", found == "SerpApi", str(found))
    press(ESCAPE)

    open_provider("sendgrid", "SendGrid")
    note = js("return document.querySelector('#add-note')?.textContent ?? ''")
    check("SendGrid asks for a limited key before one is pasted", "separate key just for Mr. Usage" in note and "cannot send mail" in note, note)
    close_sheet("add")
    # A provider with an extra setting: updates from the poller must not wipe
    # what the user is typing. Changing the interval sends one per provider.
    check("the add screen opens on the key", open_provider("azure quantum", "Azure Quantum"))
    type_in("#add-config", "half typed")
    for seconds in (1800, 900):
        js("window.__TAURI_INTERNALS__.invoke('update_settings', {pollIntervalSecs: arguments[0], theme: 'system', alerts: 'off'})", seconds)
        time.sleep(1)
    check("an update keeps a half-typed identifier", js("return document.getElementById('add-config').value") == "half typed")
    close_sheet("add")

    open_provider("serpapi", "SerpApi")
    check("endpoint shown before saving", js("return [...document.querySelectorAll('#add .address')].some(a=>a.textContent==='https://serpapi.com/account.json')"))
    type_in("#add-key", KEY)
    press(ENTER)
    # A fake key is refused, or cannot be checked without a network. Both say so in the sheet.
    said = wait_for("const e=[...document.querySelectorAll('#add [role=alert]')].find(e=>e.textContent); return e?e.textContent:null", 40)
    check("the first check ran and says what went wrong", said is not None and ("SerpApi" in said or "reach" in said or "connection" in said), said)
    check("the message does not contain the key", said is not None and KEY not in said)
    check("input cleared after save", js("return [...document.querySelectorAll('input')].every(i=>i.type!=='password'||i.value==='')"))
    found = secret_search()
    check("key is in the OS keystore (Secret Service)", "serpapi" in found and "mr-usage" in found)
    check("full key never in the DOM", KEY not in js("return document.documentElement.outerHTML"))
    close_sheet("add")
    err = wait_for("const e=document.querySelector('.card[data-id=serpapi] .error-strip p, .down p'); return e?e.textContent:null", 10)
    check("the card or the summary says so too", err is not None and KEY not in err, err)
    click(".card[data-id=serpapi] .chevron")
    hint = wait_for("const d=[...document.querySelectorAll('.facts dt')].find(x=>x.textContent==='Key'); return d?d.nextElementSibling.textContent:null", 10)
    check("masked key hint shown (last four characters only)", hint == "••••" + KEY[-4:], hint)
    shot("02-key-saved-light.png")

    click("#open-settings")
    wait_for("return document.querySelector('#settings').open", 10)
    click("#settings [data-value=dark]")
    check("dark theme applied", wait_for("return document.documentElement.getAttribute('data-theme')==='dark'", 10))
    click("#settings button", "Take the tour")
    check("the tour opens from Settings", wait_for("return document.querySelector('#tour').open && document.querySelector('.tour-count').textContent==='Step 1 of 4'", 10))
    close_sheet("tour")
    close_sheet("settings")
    shot("03-key-saved-dark.png")

    r = js("return [...document.querySelectorAll('.card[data-id=serpapi] .actions button')].map(b=>b.textContent)")
    check("the card has Refresh, Replace and Forget", {"Refresh", "Replace key", "Forget key"} <= set(r), str(r))
    click(".card[data-id=serpapi] .actions button", "Forget key")
    time.sleep(0.3)
    check("forgetting asks first, on the safe answer", js("return document.activeElement.textContent") == "Keep it")
    click(".card[data-id=serpapi] .actions .danger", "Forget key")
    gone = wait_for("return document.querySelectorAll('.card.keyed').length===0 ? 'gone' : null", 10)
    check("forget removes the card", gone)
    check("forget removes the key from the OS keystore", "serpapi" not in secret_search())
    shot("04-after-forget.png")
    for _ in range(20):
        saved = json.load(open(SETTINGS))
        if not any(left in json.dumps(saved) for left in LEFT): break
        time.sleep(0.5)
    check("the settings file no longer names them", not any(left in json.dumps(saved) for left in LEFT), json.dumps(saved))
    check("the other settings survive the update", saved["enabled"][:1] == ["deepseek"] and saved["pinned"] == ["deepseek"]
          and saved["pollIntervalSecs"] == 900 and saved["providerConfig"] == {"deepgram": "project-1"})

    # Commands called the way the window calls them, through the granted IPC.
    def call(command, args):
        js("const [c, a] = arguments; window.__answer = null; window.__TAURI_INTERNALS__.invoke(c, a)"
           ".then(v => { window.__answer = {ok: v}; }, e => { window.__answer = {error: String(e)}; });", command, args)
        return wait_for("return window.__answer", 30) or {}
    for provider in ("serpapi", "tavily"):
        call("save_key", {"providerId": provider, "key": KEY})
    # A key from 1.0 that turned up again after the start.
    for left in LEFT: store(left, "retired-e2e-0123456789")
    before_removal = secret_search()
    refused = call("forget_all_keys", {"confirmed": False})
    check("removing every key needs a yes", "Confirm first" in refused.get("error", "") and "serpapi" in before_removal and secret_search() == before_removal, str(refused))
    removed = call("forget_all_keys", {"confirmed": True})
    left = secret_search()
    check("every key is removed at once", "error" not in removed and "serpapi" not in left and "tavily" not in left, str(removed))
    check("with the keys of the providers that have left, and nothing of anybody else", not any(map(stored, LEFT)) and stored("e2e-bystander"))
    check("and every card with it", wait_for("return document.querySelectorAll('.card.keyed').length===0 ? 'gone' : null", 10))

    # The network may be missing or GitHub may refuse. Both have to be readable.
    update = call("check_for_updates", {})
    found = update.get("ok") or {}
    check("the update check answers in words or with a version",
          (set(found) == {"current", "latest", "updateAvailable", "releasesPage"} and found["releasesPage"].startswith("https://github.com/"))
          or update.get("error", "").startswith(("GitHub", "Network error", "Something between")), str(update))

    # A second start hands over to the window that is open.
    second = subprocess.run([APP], capture_output=True, text=True, timeout=30)
    running = subprocess.run(["pgrep", "-c", "-x", "mr-usage"], capture_output=True, text=True).stdout.strip()
    check("a second start ends at once and leaves one copy", second.returncode == 0 and running == "1", f"exit {second.returncode}, running {running}")
    check("the open window still answers", js("return document.readyState") == "complete")
    before = js("return location.href")
    js("setTimeout(() => { location.href = 'https://example.com/'; }, 0); return true")
    time.sleep(3)
    after = js("return location.href")
    check("navigation guard blocks remote pages", after == before and "example.com" not in after, f"{before} -> {after}")

    # A new computer: no settings file and no key.
    def restart(ready=".first-run"):
        global sid
        try: req("DELETE", f"/session/{sid}")
        except Exception as e: print("delete session:", e)
        for _ in range(40):
            if subprocess.run(["pgrep", "-x", "mr-usage"], capture_output=True).returncode: break
            time.sleep(0.25)
        sid = new_session()
        check(f"the window comes up with {ready}", wait_for(f"return document.querySelector('{ready}') !== null", 30))
        return wait_for("return document.querySelector('#tour').open", 4)
    kept = open(SETTINGS).read()
    os.remove(SETTINGS)
    check("the tour opens by itself on a new computer", restart())
    shot("05-tour.png")
    for step in range(3): click("#tour .gold", "Next")
    check("its last step leads to the first key", js("return document.querySelector('#tour .gold').textContent") == "Add your first key")
    check("Escape leaves it", close_sheet("tour"))
    time.sleep(0.5)
    check("only that it was seen is saved", json.load(open(SETTINGS)).get("tourSeen") is True)
    check("and it does not open again", not restart())
    # Somebody from 1.0, whose file knows nothing of a tour.
    old = json.loads(kept)
    old.pop("tourSeen"), old.pop("alerts")
    old["enabled"] = ["serpapi"]
    store("serpapi", KEY)
    json.dump(old, open(SETTINGS, "w"))
    check("somebody updating with a key gets the small card and no tour", not restart(".card[data-id=serpapi]") and js("return document.querySelector('.tour-line') !== null"))
    click(".tour-line button", "Not now")
    time.sleep(0.5)
    check("which goes away for good", js("return document.querySelector('.tour-line') === null") and json.load(open(SETTINGS)).get("tourSeen") is True)
    # A keystore that takes its time, as one does that asks for a password first.
    click("#tab-all")
    time.sleep(1)
    try: req("DELETE", f"/session/{sid}")
    except Exception as e: print("delete session:", e)
    check("the keystore can be paused", signal_keyring(signal.SIGSTOP))
    paused = time.time()
    sid = new_session()
    said = wait_for("return document.querySelector('.store-wait')?.textContent", 20)
    check("a slow keystore gets a waiting message and not the first screen",
          said is not None and "Waiting for your saved keys" in said and not js("return document.querySelector('.first-run') !== null"), said)
    shot("06-waiting.png")
    time.sleep(max(0, paused + 6 - time.time()))
    signal_keyring(signal.SIGCONT)
    check("the card comes once it answers", wait_for("return document.querySelector('.card[data-id=serpapi]') !== null && !document.querySelector('.store-wait')", 15))
    check("and the window stays on the tab it was left on", js("return document.querySelector('#tab-all').getAttribute('aria-selected')") == "true")
finally:
    signal_keyring(signal.SIGCONT)
    try: req("DELETE", f"/session/{sid}")
    except Exception as e: print("delete session:", e)

json.dump(results, open(os.path.join(OUT, "results.json"), "w"), indent=1)
print("SUMMARY", sum(ok for _, ok, _ in results), "/", len(results))
