Unicode true
RequestExecutionLevel user
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "WordFunc.nsh"
!include "LogicLib.nsh"
!define PRODUCTNAME "Zephium"
!define EXE "zephium-desktop.exe"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCTNAME}"
!define CLIENT "Software\Clients\StartMenuInternet\${PRODUCTNAME}"
!define CLASS "Software\Classes\ZephiumURL"
!define RUNTIME "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!define MUI_ICON "..\icons\icon.ico"
!define MUI_UNICON "..\icons\icon.ico"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "..\installer\nsis-header.bmp"
Name "Zephium"
OutFile "${OUT}\Zephium_${VERSION}_x64-setup.exe"
InstallDir "$LOCALAPPDATA\Zephium"
Var Restart
Var Previous
Var Installed
Var Updating
SetCompressor /SOLID lzma
VIProductVersion "${NUMERIC_VERSION}.0"
VIAddVersionKey "ProductName" "Zephium"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "Zephium installer"
VIAddVersionKey "LegalCopyright" "Copyright 2026 Zephium"
VIAddVersionKey "FileVersion" "${VERSION}"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!include "installer-hooks.nsh"

Function .onInit
  SetRegView 64
  ReadRegStr $Installed HKCU "${UNINSTALL}" "InstallLocation"
  ; 1.0 quoted its location. Only unwrap a matching pair.
  StrCpy $0 $Installed 1
  StrCpy $1 $Installed 1 -1
  ${If} $0 == '"'
  ${AndIf} $1 == '"'
    StrCpy $Installed $Installed -1 1
  ${EndIf}
  ReadRegStr $Previous HKCU "${UNINSTALL}" "DisplayVersion"
  ${GetParameters} $0
  ; The 1.0 updater appends untrusted launch arguments after /ARGS.
  StrCpy $1 $0 19
  ${If} $1 == "/P /R /UPDATE /ARGS"
    SetSilent silent
    StrCpy $Restart 1
    StrCpy $Updating 1
    StrCpy $INSTDIR $Installed
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $Updating 1
  ${EndIf}
  ${If} $Installed != ""
    ${If} $INSTDIR == "$LOCALAPPDATA\Zephium"
    ${AndIf} $Updating != 1
      StrCpy $INSTDIR $Installed
    ${EndIf}
    ReadRegStr $0 HKCU "${UNINSTALL}" "MainBinaryName"
    ${If} $Installed != "$INSTDIR"
    ${OrIf} $0 != "${EXE}"
      Goto refused
    ${EndIf}
    ; Manual setup can finish a first install interrupted before DisplayVersion.
    ${If} $Previous == ""
    ${AndIf} $Updating != 1
      Goto runtime
    ${EndIf}
    ; VersionCompare accepts non-numeric suffixes. Only compare stable triples.
    StrCpy $0 0
    StrCpy $1 0
    StrCpy $2 0
    StrCpy $6 0
    version_loop:
      StrCpy $3 $Previous 1 $0
      StrCmp $3 "" version_end
      ${If} $3 == "."
        StrCmp $2 0 refused
        IntOp $1 $1 + 1
        StrCpy $2 0
        StrCpy $6 0
      ${Else}
        StrCpy $4 "0123456789"
        digit:
          StrCmp $4 "" refused
          StrCpy $5 $4 1
          StrCpy $4 $4 "" 1
          StrCmp $5 $3 +1 digit
        ${If} $2 != 0
        ${AndIf} $6 == 0
          Goto refused
        ${EndIf}
        IntOp $2 $2 + 1
        IntOp $6 $6 * 10
        IntOp $6 $6 + $3
        IntCmp $6 65535 +1 +1 refused
      ${EndIf}
      IntOp $0 $0 + 1
      Goto version_loop
    version_end:
    StrCmp $2 0 refused
    StrCmp $1 2 +1 refused
    ${VersionCompare} "$Previous" "${VERSION}" $1
    StrCmp $1 1 refused
    ${If} $Updating == 1
      ${IfNot} ${FileExists} "$INSTDIR\${EXE}"
      ${OrIf} $1 != 2
        Goto refused
      ${EndIf}
    ${EndIf}
  ${ElseIf} $Updating == 1
  ${OrIf} $Previous != ""
    Goto refused
  ${EndIf}
  Goto runtime
  refused:
    MessageBox MB_ICONSTOP "Check the installed version and folder before updating Zephium." /SD IDOK
    SetErrorLevel 1
    Abort
  runtime:
  SetRegView 32
  ReadRegStr $0 HKLM "${RUNTIME}" "pv"
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKCU "${RUNTIME}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    MessageBox MB_ICONSTOP "Install the Microsoft Edge WebView2 Runtime, then run setup again." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
FunctionEnd

Section "Zephium"
  SetRegView 64
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  ; Probe before moving the current application. Never launch a real profile.
  ClearErrors
  File /oname=zephium-next.exe "${STAGE}\zephium-shell.exe"
  IfErrors failed
  nsExec::ExecToStack /TIMEOUT=120000 '"$INSTDIR\zephium-next.exe" --temporary --verify-start ${VERSION}'
  Pop $0
  Pop $1
  StrCmp $0 "0" 0 failed
  ; Back up first. Neither replacement nor rollback removes the live name
  ; before the same-volume rename succeeds (REPLACE_EXISTING | WRITE_THROUGH).
  StrCpy $3 0
  IfFileExists "$INSTDIR\${EXE}" 0 replace
  Delete "$INSTDIR\zephium-previous.exe"
  System::Call 'kernel32::CopyFileW(w "$INSTDIR\${EXE}", w "$INSTDIR\zephium-previous.exe", i 1) i .r0'
  StrCmp $0 0 failed
  StrCpy $3 1
  replace:
    StrCpy $2 80
  retry:
    System::Call 'kernel32::MoveFileExW(w "$INSTDIR\zephium-next.exe", w "$INSTDIR\${EXE}", i 9) i .r0'
    StrCmp $0 0 0 probe
    Sleep 100
    IntOp $2 $2 - 1
    IntCmp $2 0 failed retry retry
  probe:
    nsExec::ExecToStack /TIMEOUT=10000 '"$INSTDIR\${EXE}" --temporary --verify-install ${VERSION}'
    Pop $0
    Pop $1
    StrCmp $0 "0" accepted
    StrCmp $3 1 restore
    Delete "$INSTDIR\${EXE}"
    Goto failed
  restore:
    StrCpy $2 80
  retry_restore:
    System::Call 'kernel32::MoveFileExW(w "$INSTDIR\zephium-previous.exe", w "$INSTDIR\${EXE}", i 9) i .r0'
    StrCmp $0 0 0 failed
    Sleep 100
    IntOp $2 $2 - 1
    ; Keep the backup if a lock prevents rollback.
    IntCmp $2 0 failed retry_restore retry_restore
  failed:
    Delete "$INSTDIR\zephium-next.exe"
    MessageBox MB_ICONSTOP "Zephium could not start. Close any open windows and check for WebView2 updates." /SD IDOK
    SetErrorLevel 1
    Abort
  accepted:
  ClearErrors
  File "${STAGE}\zephium-cli.exe"
  File /r "${STAGE}\licenses"
  IfErrors failed
  !insertmacro NSIS_HOOK_POSTINSTALL
  ClearErrors
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Zephium.lnk" "$INSTDIR\${EXE}"
  ; Register the unpackaged application's toast identity at install time.
  WriteRegStr HKCU "Software\Classes\AppUserModelId\${BUNDLEID}" "DisplayName" "Zephium"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Zephium"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "Zephium"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${UNINSTALL}" "MainBinaryName" "${EXE}"
  IfErrors failed
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${CLASS}" "" "${PRODUCTNAME} Web Page"
  WriteRegStr HKCU "${CLASS}" "URL Protocol" ""
  WriteRegStr HKCU "${CLASS}\DefaultIcon" "" '"$INSTDIR\${EXE}",0'
  WriteRegStr HKCU "${CLASS}\shell\open\command" "" '"$INSTDIR\${EXE}" -- "%1"'
  WriteRegStr HKCU "${CLIENT}" "" "Zephium"
  WriteRegStr HKCU "${CLIENT}\shell\open\command" "" '"$INSTDIR\${EXE}"'
  WriteRegStr HKCU "${CLIENT}\DefaultIcon" "" '"$INSTDIR\${EXE}",0'
  WriteRegStr HKCU "${CLIENT}\Capabilities" "ApplicationName" "Zephium"
  WriteRegStr HKCU "${CLIENT}\Capabilities" "ApplicationDescription" "Browse the web and work together on one canvas."
  WriteRegStr HKCU "${CLIENT}\Capabilities" "ApplicationIcon" '"$INSTDIR\${EXE}",0'
  WriteRegStr HKCU "${CLIENT}\Capabilities\URLAssociations" "http" "ZephiumURL"
  WriteRegStr HKCU "${CLIENT}\Capabilities\URLAssociations" "https" "ZephiumURL"
  WriteRegStr HKCU "${CLIENT}\Capabilities\FileAssociations" ".pdf" "ZephiumURL"
  WriteRegStr HKCU "${CLIENT}\Capabilities\FileAssociations" ".html" "ZephiumURL"
  WriteRegStr HKCU "${CLIENT}\Capabilities\FileAssociations" ".htm" "ZephiumURL"
  WriteRegStr HKCU "Software\RegisteredApplications" "${PRODUCTNAME}" "${CLIENT}\Capabilities"
  IfErrors failed
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  IfErrors failed
  Delete "$INSTDIR\zephium-previous.exe"
  ${If} $Restart == 1
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

Section "Uninstall"
  SetRegView 64
  SetShellVarContext current
  ClearErrors
  Delete "$INSTDIR\${EXE}"
  ${If} ${Errors}
    MessageBox MB_ICONSTOP "Close Zephium before uninstalling." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  !insertmacro NSIS_HOOK_PREUNINSTALL
  Delete "$SMPROGRAMS\Zephium.lnk"
  DeleteRegValue HKCU "Software\Classes\AppUserModelId\${BUNDLEID}" "DisplayName"
  DeleteRegKey /ifempty HKCU "Software\Classes\AppUserModelId\${BUNDLEID}"
  Delete "$INSTDIR\zephium-cli.exe"
  Delete "$INSTDIR\uninstall.exe"
  Delete "$INSTDIR\licenses\blocker\CC-BY-SA-3.0.txt"
  Delete "$INSTDIR\licenses\blocker\GPL-3.0.txt"
  Delete "$INSTDIR\licenses\blocker\NOTICE.txt"
  Delete "$INSTDIR\licenses\blocker\NOTICE-cookies.txt"
  RMDir "$INSTDIR\licenses\blocker"
  Delete "$INSTDIR\licenses\Zephium-MPL-2.0.txt"
  Delete "$INSTDIR\licenses\Fonts.txt"
  Delete "$INSTDIR\licenses\Hugeicons.txt"
  Delete "$INSTDIR\licenses\Geist.txt"
  Delete "$INSTDIR\licenses\Solar icons.txt"
  Delete "$INSTDIR\licenses\Solar icons, CC BY 4.0.txt"
  Delete "$INSTDIR\licenses\THIRD_PARTY_NOTICES.txt"
  RMDir "$INSTDIR\licenses"
  RMDir "$INSTDIR"
  ReadRegStr $0 HKCU "${UNINSTALL}" "InstallLocation"
  ${If} $0 == "$INSTDIR"
    !insertmacro NSIS_HOOK_POSTUNINSTALL
    DeleteRegKey HKCU "${UNINSTALL}"
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  ${EndIf}
SectionEnd
