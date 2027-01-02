; The package's look at who uses launcher.exe, in place of Tauri's `CheckIfAppIsRunning`
; (hooks.nsh takes that one out and includes this file where a macro can be replaced).
;
; Tauri's ends the install at once when Windows may not close the user of the file: a
; launcher started as administrator, or an antivirus that looks through the file at that
; moment. Nothing here needs that: the new program waits whole beside the old one and takes
; its place by a rename, which a file in use allows. So an install waits for the
; file a little, closes what it may close, and goes on in any case. An uninstall still
; stops, since a program in use cannot be deleted.
;
; `!else` is not used: makensis 3 loses it in a macro defined inside another one.
!macro CheckIfAppIsRunning executablePath productName
  !define UniqueID ${__LINE__}
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  StrCpy $4 0
  StrCpy $5 0
  launcher_look_${UniqueID}:
    !insertmacro RestartManager_StartSession $RestartManagerSession
    StrCmp $RestartManagerSession "" launcher_free_${UniqueID}
    !insertmacro RestartManager_RegisterFile $RestartManagerSession "${executablePath}"
    IntCmp $0 0 0 launcher_end_${UniqueID} launcher_end_${UniqueID}
    System::Call 'RSTRTMGR::RmGetList(p $RestartManagerSession, *i .r1, *i .r2, p 0, *i .r3) i .r0'
    ; ERROR_MORE_DATA: some program uses the file.
    IntCmp $0 ${ERROR_MORE_DATA} 0 launcher_end_${UniqueID} launcher_end_${UniqueID}
    ; The first second only waits: an antivirus lets go by itself, and a launcher that is
    ; closing ends by itself.
    IntCmp $4 4 0 launcher_wait_${UniqueID} 0
    ; $3 holds why a program cannot be closed (another user's, a service, this one).
    IntCmp $3 0 0 launcher_wait_${UniqueID} launcher_wait_${UniqueID}
    IfSilent launcher_close_${UniqueID}
    ; The player is asked once; a program that did not close is then tried again quietly.
    StrCmp $5 1 launcher_close_${UniqueID}
    StrCmp $PassiveMode 1 launcher_close_${UniqueID}
    nsis_tauri_utils::StrReplace "$(appRunningOkKill)" "{{product_name}}" "${productName}"
    Pop $AppRunningPrompt
    MessageBox MB_OKCANCEL "$AppRunningPrompt" IDOK launcher_close_${UniqueID}
    !insertmacro RestartManager_EndSession $RestartManagerSession
    Abort
  launcher_close_${UniqueID}:
    StrCpy $5 1
    System::Call 'RSTRTMGR::RmShutdown(p $RestartManagerSession, i ${RmForceShutdown}, p 0) i .r0'
    IntCmp $0 0 launcher_end_${UniqueID}
  launcher_wait_${UniqueID}:
    !insertmacro RestartManager_EndSession $RestartManagerSession
    IntOp $4 $4 + 1
    Sleep 250
    IntCmp $4 24 0 launcher_look_${UniqueID} 0
    !ifdef __UNINSTALL__
      nsis_tauri_utils::StrReplace "$(failedToKillApp)" "{{product_name}}" "${productName}"
      Pop $FailedToKillAppMessage
      Abort $FailedToKillAppMessage
    !endif
    Goto launcher_free_${UniqueID}
  launcher_end_${UniqueID}:
    !insertmacro RestartManager_EndSession $RestartManagerSession
  launcher_free_${UniqueID}:
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
  !undef UniqueID
!macroend
