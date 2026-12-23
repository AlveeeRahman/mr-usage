"""End-to-end check of the real app on Linux, driven through tauri-driver.

Usage: python3 -I e2e/drive.py <output-dir> <path-to-built-app>
Needs: tauri-driver listening on 127.0.0.1:4444 (with WebKitWebDriver), a
display, a running unlocked Secret Service, and `secret-tool`. Standard
library only. The key below is random and is not a real SerpApi key; the
vendor either rejects it (401) or is unreachable, and both paths must end in
an on-card error that does not contain the key.
"""
import base64, json, os, subprocess, sys, time, urllib.request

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
LEFT = ["elicit", "mangools", "xai"]
SETTINGS = os.path.join(os.environ["XDG_CONFIG_HOME"], "io.github.alveeerahman.mr-usage", "settings.json")
os.makedirs(os.path.dirname(SETTINGS), exist_ok=True)
with open(SETTINGS, "w") as f:
    json.dump({"pollIntervalSecs": 900, "enabled": LEFT + ["deepseek"], "theme": "system", "pinned": LEFT + ["deepseek"],
               "collapsed": LEFT, "view": "all", "providerConfig": {"xai": "old-team", "deepgram": "project-1"}}, f)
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

try:
    n = wait_for("return document.querySelectorAll('#add-provider option').length", 30)
    check("IPC works under connect-src 'none' (providers listed)", n >= 9, f"{n} providers")
    footer = js("return document.getElementById('footer').textContent")
    check("footer names the keystore", "Secret Service" in (footer or ""), footer)
    check("no inline style attributes in the DOM", js("return document.querySelectorAll('[style]').length") == 0)
    check("window.__TAURI__ global is absent", js("return typeof window.__TAURI__") == "undefined")
    shot("01-empty.png")
    for left in LEFT:
        check(f"{left} is not offered", js(f"return document.querySelector('#add-provider option[value={left}]') === null"))
    end = time.time() + 20
    while any(map(stored, LEFT)) and time.time() < end: time.sleep(0.5)
    check("the start removes the old keys from the OS keystore", not any(map(stored, LEFT)))
    check("the start leaves other entries alone", stored("e2e-bystander"))

    js("const s=document.getElementById('add-provider'); s.value='sendgrid'; s.dispatchEvent(new Event('change'));")
    note = js("const n=document.getElementById('add-note'); return n.hidden ? '' : n.textContent")
    check("SendGrid asks for a limited key before one is pasted", "separate key just for Mr. Usage" in note and "cannot send mail" in note, note)
    # A provider with an extra setting: updates from the poller must not wipe
    # what the user is typing. Changing the interval sends one per provider.
    js("const s=document.getElementById('add-provider'); s.value='azurequantum'; s.dispatchEvent(new Event('change'));")
    js("document.getElementById('add-config').value = 'half typed';")
    js("const i=document.getElementById('poll-interval'); i.value='900'; i.dispatchEvent(new Event('change'));")
    wait_for("return document.getElementById('settings-status').textContent==='Saved.'", 10)
    time.sleep(1)
    check("an update keeps a half-typed identifier", js("return document.getElementById('add-config').value") == "half typed")
    js("const s=document.getElementById('add-provider'); s.value='serpapi'; s.dispatchEvent(new Event('change'));")
    check("endpoint shown before saving", js("return document.getElementById('add-endpoint').textContent") == "https://serpapi.com/account.json")
    req("POST", f"/session/{sid}/element/{el('#add-key')}/value", {"text": KEY})
    req("POST", f"/session/{sid}/element/{el('#add-save')}/click", {})
    status = wait_for("const t=document.getElementById('add-status').textContent; return t.startsWith('Saved')?t:null", 20)
    check("save_key succeeded", status, status)
    check("input cleared after save", js("return document.getElementById('add-key').value") == "")
    found = secret_search()
    check("key is in the OS keystore (Secret Service)", "serpapi" in found and "mr-usage" in found)
    hint = wait_for("const d=[...document.querySelectorAll('.facts dt')].find(x=>x.textContent==='Key'); return d?d.nextElementSibling.textContent:null", 10)
    check("masked key hint shown (last four characters only)", hint == "••••" + KEY[-4:], hint)
    check("full key never in the DOM", KEY not in js("return document.documentElement.outerHTML"))
    err = wait_for("const e=document.querySelector('.card .error'); return e?e.textContent:null", 40)
    check("first poll ran and the card shows an error for the fake key", err, err)
    check("error text does not contain the key", err is not None and KEY not in err)
    shot("02-key-saved-light.png")

    js("const t=document.getElementById('theme'); t.value='dark'; t.dispatchEvent(new Event('change'));")
    check("dark theme applied", wait_for("return document.documentElement.getAttribute('data-theme')==='dark'", 10))
    shot("03-key-saved-dark.png")

    r = js("return [...document.querySelectorAll('.card.keyed button')].map(b=>b.textContent)")
    check("keyed card has Refresh and Forget", "Refresh" in r and "Forget key" in r, str(r))
    check("only the keyed card is expanded", js("return document.querySelectorAll('.card.keyed').length") == 1)
    js("[...document.querySelectorAll('.card.keyed button')].find(b=>b.textContent==='Forget key').click()")
    time.sleep(0.3)
    js("[...document.querySelectorAll('.card.keyed button')].find(b=>b.textContent.startsWith('Click again')).click()")
    gone = wait_for("return document.querySelectorAll('.card.keyed').length===0 ? 'gone' : null", 10)
    check("forget removes the card", gone)
    check("forget removes the key from the OS keystore", "serpapi" not in secret_search())
    js("const t=document.getElementById('theme'); t.value='system'; t.dispatchEvent(new Event('change'));")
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
    before_removal = secret_search()
    refused = call("forget_all_keys", {"confirmed": False})
    check("removing every key needs a yes", "Confirm first" in refused.get("error", "") and "serpapi" in before_removal and secret_search() == before_removal, str(refused))
    removed = call("forget_all_keys", {"confirmed": True})
    left = secret_search()
    check("every key is removed at once", "error" not in removed and "serpapi" not in left and "tavily" not in left, str(removed))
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
finally:
    try: req("DELETE", f"/session/{sid}")
    except Exception as e: print("delete session:", e)

json.dump(results, open(os.path.join(OUT, "results.json"), "w"), indent=1)
print("SUMMARY", sum(ok for _, ok, _ in results), "/", len(results))
