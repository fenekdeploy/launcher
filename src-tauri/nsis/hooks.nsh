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

; An install that gives up says why by its exit code (crates/setup/src/outcome.rs
; `PACKAGE_WRITE`, `PACKAGE_PLACE`), in place of NSIS' plain 2, which an uninstall keeps
; for an open launcher it could not close (in-use.nsh).
!define LAUNCHER_EXIT_WRITE 101
!define LAUNCHER_EXIT_PLACE 102

!define LAUNCHER_HOOKS "${__FILEDIR__}"

; A program is never written over the one in use: the package empties a file
; before it writes it, so an install cut short (Windows shutting down, a full disk, the
; process ended) left a launcher.exe of 0 bytes, which nothing on the computer repairs.
; The new file is written whole beside the old one as <name>.new and takes its place in
; one step; until then the old one is untouched.
;
; Tauri's template has its own plain `File launcher.exe` between the two hooks.
; `SetOverwrite off` makes it leave a file that is there alone; on a first install it
; writes the file, and the same file then takes its place. The plain entries stay in the
; package: crates/setup/src/nsis.rs, also the one in launchers already out, finds the
; programs by them.
!macro LAUNCHER_WRITE_BESIDE NAME SOURCE
  SetOutPath "$INSTDIR"
  Delete "$INSTDIR\${NAME}.new"
  ClearErrors
  SetOverwrite on
  File "/oname=${NAME}.new" "${SOURCE}"
  SetOverwrite off
  ; Silent, the package passes over a file it could not open.
  ${If} ${Errors}
    SetErrorLevel ${LAUNCHER_EXIT_WRITE}
    Abort
  ${EndIf}
!macroend

; Puts <name>.new in place of <name>. An antivirus may hold either for a moment, so it is
; tried for ten seconds; a program that still runs cannot be replaced, but can be renamed.
; The install still succeeds over a file held by something else when that file will do:
; SPARE is "1" for one already of this package, whole (a first install), or one whose older
; version serves until the next update (our uninstaller).
!macro LAUNCHER_PUT_IN_PLACE NAME SPARE
  Push $0
  Push $1
  ; On the disk before the name changes hands, so a power cut leaves no empty file.
  ; GENERIC_WRITE, OPEN_EXISTING.
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\${NAME}.new", i 0x40000000, i 0, p 0, i 3, i 0, p 0) p .r0'
  ${If} $0 <> -1
    System::Call 'kernel32::FlushFileBuffers(p r0)'
    System::Call 'kernel32::CloseHandle(p r0)'
  ${EndIf}
  StrCpy $1 0
  ${Do}
    ; MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH
    System::Call 'kernel32::MoveFileExW(w "$INSTDIR\${NAME}.new", w "$INSTDIR\${NAME}", i 9) i .r0'
    ${If} $0 <> 0
      ${Break}
    ${EndIf}
    IntOp $1 $1 + 1
    Sleep 250
  ${LoopUntil} $1 >= 40
  ${If} $0 = 0
    Delete "$INSTDIR\${NAME}.old"
    ClearErrors
    Rename "$INSTDIR\${NAME}" "$INSTDIR\${NAME}.old"
    Rename "$INSTDIR\${NAME}.new" "$INSTDIR\${NAME}"
    ${If} ${Errors}
      ${IfNot} ${FileExists} "$INSTDIR\${NAME}"
        Rename "$INSTDIR\${NAME}.old" "$INSTDIR\${NAME}"
      ${EndIf}
      Delete "$INSTDIR\${NAME}.new"
      ${IfNot} ${FileExists} "$INSTDIR\${NAME}"
      ${OrIf} "${SPARE}" != "1"
        Pop $1
        Pop $0
        SetErrorLevel ${LAUNCHER_EXIT_PLACE}
        Abort
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ; Left while the old program runs; the next install removes it.
  Delete "$INSTDIR\${NAME}.old"
  Pop $1
  Pop $0
!macroend

; An install that ends early (no room on the disk) gives back what it had written: the
; new file would keep a full disk full.
Function .onInstFailed
  Delete "$INSTDIR\launcher.exe.new"
  Delete "$INSTDIR\launcher-uninstall.exe.new"
FunctionEnd

; "1" when no launcher was here before: what Tauri's template writes is then this
; package's own, whole.
Var LauncherFirst

!macro NSIS_HOOK_PREINSTALL
  !macroundef CheckIfAppIsRunning
  !include "${LAUNCHER_HOOKS}\in-use.nsh"
  StrCpy $LauncherFirst "0"
  ${IfNot} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    StrCpy $LauncherFirst "1"
  ${EndIf}
  !insertmacro LAUNCHER_WRITE_BESIDE "${MAINBINARYNAME}.exe" "${MAINBINARYSRCPATH}"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro LAUNCHER_PUT_IN_PLACE "${MAINBINARYNAME}.exe" $LauncherFirst
  WriteRegStr SHCTX "${LAUNCHER_LINKS}" "" "URL:${PRODUCTNAME}"
  WriteRegStr SHCTX "${LAUNCHER_LINKS}" "URL Protocol" ""
  WriteRegStr SHCTX "${LAUNCHER_LINKS}\DefaultIcon" "" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\",0"
  WriteRegStr SHCTX "${LAUNCHER_LINKS}\shell\open\command" "" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\""
  !if /FileExists "${LAUNCHER_UNINSTALLER}"
    !insertmacro LAUNCHER_WRITE_BESIDE "launcher-uninstall.exe" "${LAUNCHER_UNINSTALLER}"
    File "/oname=launcher-uninstall.exe" "${LAUNCHER_UNINSTALLER}"
    !insertmacro LAUNCHER_PUT_IN_PLACE "launcher-uninstall.exe" "1"
    WriteRegStr SHCTX "${UNINSTKEY}" "UninstallString" "$\"$INSTDIR\launcher-uninstall.exe$\" --uninstall"
    WriteRegStr SHCTX "${UNINSTKEY}" "QuietUninstallString" "$\"$INSTDIR\launcher-uninstall.exe$\" --uninstall --silent"
  !endif
  SetOverwrite on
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
  ; What an install cut short left.
  Delete "$INSTDIR\${MAINBINARYNAME}.exe.new"
  Delete "$INSTDIR\${MAINBINARYNAME}.exe.old"
  Delete "$INSTDIR\launcher-uninstall.exe.new"
  Delete "$INSTDIR\launcher-uninstall.exe.old"
  RMDir "$INSTDIR"
!macroend
