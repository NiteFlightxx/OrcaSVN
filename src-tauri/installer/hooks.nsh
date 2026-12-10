; Update the per-user PATH through the registry: [Environment]::GetEnvironmentVariable
; returns expanded values, and writing those back would permanently replace entries
; such as %JAVA_HOME%\bin with literal paths. The install directory is passed through
; the environment because it may contain characters that are special to PowerShell.
!macro ORCASVN_UPDATE_USER_PATH SCRIPT
  System::Call 'kernel32::SetEnvironmentVariable(t "ORCASVN_INSTDIR", t "$INSTDIR")'
  nsExec::Exec `powershell -NoProfile -ExecutionPolicy Bypass -Command "$$d=$$env:ORCASVN_INSTDIR; $$k=[Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment'); $$p=$$k.GetValue('Path','',[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames); $$parts=@($$p -split ';' | Where-Object { $$_ -and $$_.TrimEnd('\') -ne $$d.TrimEnd('\') }); ${SCRIPT}; $$k.Close()"`
  ; nsExec leaves its result on the stack.
  Exch $0
  StrCmp $0 "0" +2
  DetailPrint "Could not update the user PATH: $0"
  Pop $0
  ; 0xFFFF is HWND_BROADCAST and 0x1A is WM_SETTINGCHANGE; a registry write does not
  ; notify other processes, and new terminals inherit their environment from Explorer.
  SendMessage 0xFFFF 0x1A 0 "STR:Environment" /TIMEOUT=5000
!macroend

; Tauri checks the current executable name. Also block replacement when the
; previous executable in this directory is still locked by a running instance.
!macro NSIS_HOOK_PREINSTALL
  ${If} ${FileExists} "$INSTDIR\OrcaSVN.exe"
    System::Call 'kernel32::CreateFileW(w "$INSTDIR\OrcaSVN.exe", i 0x40000000, i 7, p 0, i 3, i 0, p 0) p.r0'
    ${If} $0 P= -1
      SetErrorLevel 1
      Abort "Close OrcaSVN before upgrading to ForkSVN."
    ${EndIf}
    System::Call 'kernel32::CloseHandle(p r0)'
  ${EndIf}
!macroend

; Migrate branded shortcuts from the same installation only.
!macro FORKSVN_MIGRATE_SHORTCUT DIRECTORY
  !insertmacro IsShortcutTarget "${DIRECTORY}\OrcaSVN.lnk" "$INSTDIR\OrcaSVN.exe"
  Pop $0
  ${If} $0 = 1
    ${IfNot} ${FileExists} "${DIRECTORY}\ForkSVN.lnk"
      Rename "${DIRECTORY}\OrcaSVN.lnk" "${DIRECTORY}\ForkSVN.lnk"
      ${If} ${FileExists} "${DIRECTORY}\ForkSVN.lnk"
        !insertmacro SetShortcutTarget "${DIRECTORY}\ForkSVN.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      ${EndIf}
    ${Else}
      !insertmacro IsShortcutTarget "${DIRECTORY}\ForkSVN.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      Pop $0
      ${If} $0 = 1
        Delete "${DIRECTORY}\OrcaSVN.lnk"
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

!macro FORKSVN_REFRESH_SHORTCUT SHORTCUT
  !insertmacro IsShortcutTarget "${SHORTCUT}" "$INSTDIR\OrcaSVN.exe"
  Pop $0
  ${If} $0 = 1
    !insertmacro SetShortcutTarget "${SHORTCUT}" "$INSTDIR\${MAINBINARYNAME}.exe"
  ${EndIf}
  !insertmacro IsShortcutTarget "${SHORTCUT}" "$INSTDIR\${MAINBINARYNAME}.exe"
  Pop $0
  ${If} $0 = 1
    !insertmacro SetLnkAppUserModelId "${SHORTCUT}"
    System::Call 'shell32::SHChangeNotify(i 0x2000, i 5, w "${SHORTCUT}", p 0)'
  ${EndIf}
!macroend

; Register the install directory in the per-user PATH for the `forksvn` command.
!macro NSIS_HOOK_POSTINSTALL
  Push $0
  Push $1
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OrcaSVN" "UninstallString"
  StrCpy $1 '"$INSTDIR\uninstall.exe"'
  ${If} $0 == $1
    Delete "$INSTDIR\OrcaSVN.exe"
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OrcaSVN"
  ${EndIf}
  !insertmacro FORKSVN_MIGRATE_SHORTCUT "$SMPROGRAMS"
  !insertmacro FORKSVN_MIGRATE_SHORTCUT "$DESKTOP"
  !insertmacro FORKSVN_REFRESH_SHORTCUT "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk"
  !insertmacro FORKSVN_REFRESH_SHORTCUT "$SMPROGRAMS\${PRODUCTNAME}.lnk"
  !insertmacro FORKSVN_REFRESH_SHORTCUT "$DESKTOP\${PRODUCTNAME}.lnk"
  ; Retarget owned shortcut files while preserving the user's pin choices.
  !insertmacro FORKSVN_REFRESH_SHORTCUT "$APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\ForkSVN.lnk"
  !insertmacro FORKSVN_REFRESH_SHORTCUT "$APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\OrcaSVN.lnk"
  System::Call 'shell32::SHChangeNotify(i 0x2000, i 5, w "$INSTDIR\${MAINBINARYNAME}.exe", p 0)'
  Pop $1
  Pop $0
  !insertmacro ORCASVN_UPDATE_USER_PATH "$$k.SetValue('Path',((@($$parts)+$$d) -join ';'),[Microsoft.Win32.RegistryValueKind]::ExpandString)"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  !insertmacro ORCASVN_UPDATE_USER_PATH "if ($$parts.Count) { $$k.SetValue('Path',($$parts -join ';'),[Microsoft.Win32.RegistryValueKind]::ExpandString) } else { $$k.DeleteValue('Path',$$false) }"
!macroend
