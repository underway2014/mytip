; Set the login default during installation, even if the user does not launch MyTip.
Var RegisterLoginStartup

!macro NSIS_HOOK_PREINSTALL
  ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
  ReadRegStr $R1 SHCTX "${UNINSTKEY}" "UninstallString"
  ${If} $R0 != ""
    ; Keep an enabled entry pointed at the current installation directory.
    StrCpy $RegisterLoginStartup 1
  ${ElseIf} $R1 == ""
  ${AndIf} $UpdateMode != 1
  ${AndIfNot} ${FileExists} "$APPDATA\${BUNDLEID}\calendar.sqlite3"
    StrCpy $RegisterLoginStartup 1
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $RegisterLoginStartup == 1
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}" '"$INSTDIR\${MAINBINARYNAME}.exe" --autostart'
  ${EndIf}
!macroend
