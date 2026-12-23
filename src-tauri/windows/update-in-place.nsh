; Running setup.exe over an older Mr. Usage updates it.
;
; Tauri's installer has an update mode for this: it replaces the program where
; it is, asks nothing, and leaves settings, keys and shortcuts alone. Tauri's
; own updater starts it with these same options. Without them, a person who
; double-clicks setup.exe is advised to uninstall first, and is offered to
; delete the settings on the way. So when an older copy is found, start again in
; update mode. An open window is closed, and the new version opens at the end.
;
; A first install, the same version and an older version keep Tauri's pages.
; A silent run (/S) never gets here: it replaces the program as it is.
!define MUI_CUSTOMFUNCTION_GUIINIT UpdateInPlace

Function UpdateInPlace
  ${GetOptions} $CMDLINE "/P" $R0
  ${IfNot} ${Errors}
    Return
  ${EndIf}
  ; `.onInit` has already put the folder of an earlier install in $INSTDIR.
  ClearErrors
  GetDLLVersion "$INSTDIR\mr-usage.exe" $R0 $R1
  GetDLLVersion "$EXEPATH" $R2 $R3
  ${If} ${Errors}
    Return
  ${EndIf}
  ; $R2 and $R3 are this installer's version, $R0 and $R1 the installed one.
  ${If} $R2 U< $R0
    Return
  ${ElseIf} $R2 = $R0
  ${AndIf} $R3 U<= $R1
    Return
  ${EndIf}
  Exec '"$EXEPATH" /P /UPDATE /R'
  Quit
FunctionEnd
