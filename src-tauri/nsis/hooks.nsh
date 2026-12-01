; Hooks into Tauri's NSIS package (stage 4).
;
; Our uninstaller (crates/setup, the installer without the package inside) goes beside
; the launcher as launcher-uninstall.exe, and Windows' app list runs it: its window,
; the wait for a running game, and on request the games, mods, worlds and sign-ins.
; It runs this package's own uninstaller (uninstall.exe /S _?=) for the program, the
; shortcuts and the app list's entry. Every install and update writes both again.
;
; The Package workflow builds it into this folder before the package. Without it (a
; build on a developer's computer) the package keeps the NSIS uninstaller alone.

!define LAUNCHER_UNINSTALLER "${__FILEDIR__}\launcher-uninstall.exe"

; The package's file details (Properties → Details) name its publisher, as the
; launcher's own exe and the installer do. Tauri's template sets the other keys but not
; this one, and includes this file before it defines MANUFACTURER, so it is read here
; from the same bundle.publisher; a missing key stops the build.
!searchparse /file "${__FILEDIR__}\..\tauri.conf.json" '"publisher": "' LAUNCHER_PUBLISHER '"'
VIAddVersionKey "CompanyName" "${LAUNCHER_PUBLISHER}"

; Links from the website: fenek://<kind>/<slug> opens the launcher with that
; page. The player's own classes (the package installs for the current user), so no
; administrator rights; the link is the only argument the launcher is given.
!define LAUNCHER_LINKS "Software\Classes\fenek"

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHCTX "${LAUNCHER_LINKS}" "" "URL:${PRODUCTNAME}"
  WriteRegStr SHCTX "${LAUNCHER_LINKS}" "URL Protocol" ""
  WriteRegStr SHCTX "${LAUNCHER_LINKS}\DefaultIcon" "" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\",0"
  WriteRegStr SHCTX "${LAUNCHER_LINKS}\shell\open\command" "" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\""
  !if /FileExists "${LAUNCHER_UNINSTALLER}"
    SetOutPath "$INSTDIR"
    File "/oname=launcher-uninstall.exe" "${LAUNCHER_UNINSTALLER}"
    WriteRegStr SHCTX "${UNINSTKEY}" "UninstallString" "$\"$INSTDIR\launcher-uninstall.exe$\" --uninstall"
    WriteRegStr SHCTX "${UNINSTKEY}" "QuietUninstallString" "$\"$INSTDIR\launcher-uninstall.exe$\" --uninstall --silent"
  !endif
!macroend

; Start with Windows: the player's own Run value, written by the launcher's
; Settings or by the installer. It goes with the launcher, but only while it starts
; this launcher (src-tauri/src/autostart.rs, crates/setup/src/choices.rs).
!define LAUNCHER_RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define LAUNCHER_RUN_VALUE "FenekLauncher"

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegKey SHCTX "${LAUNCHER_LINKS}"
  Push $0
  ReadRegStr $0 HKCU "${LAUNCHER_RUN_KEY}" "${LAUNCHER_RUN_VALUE}"
  StrCmp $0 "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" --background" 0 +2
    DeleteRegValue HKCU "${LAUNCHER_RUN_KEY}" "${LAUNCHER_RUN_VALUE}"
  Pop $0
  ; When the NSIS uninstaller runs alone. While ours runs it, ours is in use here and
  ; stays: it removes itself and the folder once it has ended.
  Delete "$INSTDIR\launcher-uninstall.exe"
  RMDir "$INSTDIR"
!macroend
