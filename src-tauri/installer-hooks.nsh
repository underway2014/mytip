; Set the login default during installation, even if the user does not launch MyTip.
Var RegisterLoginStartup
Var UpgradeBeforeFirstLaunch

!macro NSIS_HOOK_PREINSTALL
  ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
  ReadRegStr $R1 SHCTX "${UNINSTKEY}" "UninstallString"
  ${If} $R1 != ""
  ${OrIf} $UpdateMode == 1
    ${IfNot} ${FileExists} "$APPDATA\${BUNDLEID}\calendar.sqlite3"
      StrCpy $UpgradeBeforeFirstLaunch 1
    ${EndIf}
  ${EndIf}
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
  ${If} $UpgradeBeforeFirstLaunch == 1
    CreateDirectory "$APPDATA\${BUNDLEID}"
    FileOpen $R0 "$APPDATA\${BUNDLEID}\upgraded-before-launch" w
    FileClose $R0
  ${EndIf}
  ${If} $RegisterLoginStartup == 1
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}" '"$INSTDIR\${MAINBINARYNAME}.exe" --autostart'
  ${EndIf}
!macroend
