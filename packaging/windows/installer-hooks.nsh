!if "${BUNDLEID}" == "app.zephium.dev"
  !define ZEPHIUM_CLI_ALIAS "zephium-dev.exe"
!else
  !define ZEPHIUM_CLI_ALIAS "zephium.exe"
!endif

!macro NSIS_HOOK_POSTINSTALL
  Push $0
  ClearErrors
  FileOpen $0 "$INSTDIR\zephium.identity" w
  IfErrors cli_identity_error
  FileWrite $0 "${BUNDLEID}"
  FileClose $0
  IfErrors cli_identity_error
  Goto cli_identity_ready
  cli_identity_error:
    Pop $0
    SetErrorLevel 1
    Abort
  cli_identity_ready:
  CreateDirectory "$INSTDIR\bin"
  System::Call 'kernel32::CopyFileW(w "$INSTDIR\zephium-cli.exe", w "$INSTDIR\bin\${ZEPHIUM_CLI_ALIAS}", i 0) i .r0'
  ${If} $0 = 0
    Pop $0
    SetErrorLevel 1
    Abort
  ${EndIf}
  Pop $0
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  Delete "$INSTDIR\zephium.identity"
  Delete "$INSTDIR\bin\${ZEPHIUM_CLI_ALIAS}"
  RMDir "$INSTDIR\bin"
  ${If} $UpdateMode <> 1
    Push $R0
    Push $R1
    ; Read the full, unexpanded registry value beyond NSIS's string limit.
    System::Call 'kernel32::SetEnvironmentVariableW(w "ZEPHIUM_UNINSTALL_BIN", w "$INSTDIR\bin")'
    nsExec::ExecToStack /TIMEOUT=10000 `$"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe$" -NoLogo -NoProfile -NonInteractive -Command "$$ErrorActionPreference = 'Stop'; $$k = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $$true); if ($$null -eq $$k) { exit 10 }; $$p = $$k.GetValue('Path', $$null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames); if ($$p -isnot [string]) { exit 10 }; $$r = [string]::Join(';', [string[]]@($$p.Split(';') | Where-Object { -not [string]::Equals($$_, $$env:ZEPHIUM_UNINSTALL_BIN, [System.StringComparison]::OrdinalIgnoreCase) })); if ($$r -ceq $$p) { exit 10 }; $$k.SetValue('Path', $$r, [Microsoft.Win32.RegistryValueKind]::ExpandString); exit 0"`
    Pop $R0
    Pop $R1
    System::Call 'kernel32::SetEnvironmentVariableW(w "ZEPHIUM_UNINSTALL_BIN", p 0)'
    ${If} $R0 == "0"
      System::Call 'user32::SendMessageTimeoutW(p 0xffff, i 0x001a, p 0, w "Environment", i 0x0002, i 200, p 0)'
    ${ElseIf} $R0 != "10"
      DetailPrint "Could not remove the Zephium command directory from your PATH."
    ${EndIf}
    Pop $R1
    Pop $R0
  ${EndIf}
!macroend

; Zephium registers itself as a browser per user when asked to become the
; default (crates/zephium-host/src/default_browser/windows.rs), under names taken from its
; product name so Stable, Nightly and Dev each have their own. Uninstalling
; removes only this product's registration so Default apps never lists a
; browser that is gone.
!macro NSIS_HOOK_POSTUNINSTALL
  Push $R0
  Push $R1
  ; The URL class is the one this product's capabilities name, and only while
  ; it is still the class Zephium wrote for it.
  ReadRegStr $R0 HKCU "Software\Clients\StartMenuInternet\${PRODUCTNAME}\Capabilities\URLAssociations" "https"
  ${If} $R0 != ""
    ReadRegStr $R1 HKCU "Software\Classes\$R0" ""
    ${If} $R1 == "${PRODUCTNAME} Web Page"
      DeleteRegKey HKCU "Software\Classes\$R0"
    ${EndIf}
  ${EndIf}
  DeleteRegKey HKCU "Software\Clients\StartMenuInternet\${PRODUCTNAME}"
  DeleteRegValue HKCU "Software\RegisteredApplications" "${PRODUCTNAME}"
  Pop $R1
  Pop $R0
!macroend
