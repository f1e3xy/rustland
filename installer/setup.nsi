Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"
!ifndef APP_EXE
  !define APP_EXE "..\target\release\rustland.exe"
!endif
!ifndef SETUP_EXE
  !define SETUP_EXE "..\target\release\Rustland-Setup.exe"
!endif
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Rustland"
!define SDK "SOFTWARE\AMD\RyzenMasterMonitoringSDK"
!define PS "$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe"
!define SAMPLE "RyzenMasterMonitoringSampleApp\bin-prebuilt\AMDRyzenMasterMonitoringSampleApp.exe"
Name "Rustland"
OutFile "${SETUP_EXE}"
InstallDir "$LOCALAPPDATA\Programs\Rustland"
BrandingText "Rustland 0.3.2"
VIProductVersion 0.3.2.0
VIAddVersionKey "ProductName" "Rustland"
VIAddVersionKey "FileDescription" "Rustland Setup"
VIAddVersionKey "FileVersion" "0.3.2"
VIAddVersionKey "LegalCopyright" "Rustland contributors"
!define MUI_ICON "rustland.ico"
!define MUI_UNICON "rustland.ico"
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_COMPONENTSPAGE_TEXT_TOP "Quit Rustland before upgrading. Optional AMD monitoring downloads the SDK (89 MB) and installs a driver that starts with Windows."
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\Rustland.exe"
!define MUI_FINISHPAGE_TEXT "Open Rustland from the Start menu. For AMD readings, open Stats and select Start AMD sensor. Approve the reader once each time you start Rustland."
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "Rustland for Windows x64" Base
  SectionIn RO
  SetRegView 64
  SetOutPath "$INSTDIR"
  File "/oname=Rustland.exe" "${APP_EXE}"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Rustland.lnk" "$INSTDIR\Rustland.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "Rustland"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "0.3.2"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\Rustland.exe"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
SectionEnd

Section "AMD Ryzen CPU temperature" Ryzen
  SetRegView 64
  ; Use native Windows modules even if the parent process is PowerShell 7.
  ReadEnvStr $9 "PSModulePath"
  System::Call 'kernel32::SetEnvironmentVariableW(w "PSModulePath", w "$WINDIR\System32\WindowsPowerShell\v1.0\Modules")'
  ReadRegStr $2 HKLM "${SDK}" "InstallationPath"
  StrCmp $2 "" download
  IfFileExists "$2\bin\Platform.dll" driver failed
download:
  IfSilent failed
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  DetailPrint "Downloading Ryzen Master Monitoring SDK 3.1.1 from AMD (89 MB)..."
  nsExec::ExecToLog '"$WINDIR\Sysnative\curl.exe" -q --fail --silent --show-error --location --proto "=https" --max-time 600 --output sdk.zip "https://docs.amd.com/api/khub/documents/kLxymA_40C4o4ENrMqdxBg/content"'
  Pop $0
  StrCmp $0 0 0 failed
  DetailPrint "Verifying archive, AMD installer hash and publisher signature..."
  nsExec::ExecToLog '"${PS}" -NoProfile -NonInteractive -Command "$$ErrorActionPreference = $\'Stop$\'; if ((Get-FileHash -LiteralPath sdk.zip).Hash -ne $\'609D0304DC992D3541E4EFB6F9C8A4670D13069BA9097975E5D74A8351239722$\') {exit 1}; Expand-Archive -LiteralPath sdk.zip -DestinationPath package; $$file = $\'package\AMDRyzenMasterMonitoringSDK.exe$\'; if ((Get-FileHash -LiteralPath $$file).Hash -ne $\'8ACD2D2F557CBBC041FC3E9B5B83DD0E39E919133FBD69AB5B4956177A43007C$\' -or (Get-AuthenticodeSignature $$file).Status -ne $\'Valid$\') {exit 2}"'
  Pop $0
  StrCmp $0 0 0 failed
  DetailPrint "Complete AMD setup and review its license in the window that opens."
  ClearErrors
  ExecShellWait "runas" "$PLUGINSDIR\package\AMDRyzenMasterMonitoringSDK.exe" "" SW_SHOWNORMAL
  IfErrors failed
  ReadRegStr $2 HKLM "${SDK}" "InstallationPath"
  StrCmp $2 "" failed
driver:
  ReadRegStr $1 HKLM "${SDK}" "VersionNumber"
  StrCmp $1 "3.1.1.5478" 0 failed
  IfFileExists "$2\bin\Device.dll" 0 failed
  IfFileExists "$2\bin\Platform.dll" 0 failed
  Call CheckDriver
  StrCmp $0 0 ready
  IfSilent failed
  DetailPrint "Verifying the AMD driver and monitoring utility..."
  nsExec::ExecToLog '"${PS}" -NoProfile -NonInteractive -Command "$$ErrorActionPreference = $\'Stop$\'; $$dir = (Get-ItemProperty -LiteralPath $\'HKLM:\${SDK}$\').InstallationPath; $$s = Join-Path $$dir $\'${SAMPLE}$\'; $$d = Join-Path $$dir $\'bin\AMDRyzenMasterDriver.sys$\'; if ((Get-FileHash -LiteralPath $$s).Hash -ne $\'7E37098A6F5165835DD3BD516C88A4CAB406FEDC1A83F8906161355AD0010133$\' -or (Get-FileHash -LiteralPath $$d).Hash -ne $\'2580552296BFDF750DF74E5FCD7AC6FF50286D5F076AFD03436B5F2345A51070$\' -or (Get-AuthenticodeSignature $$s).Status -ne $\'Valid$\' -or (Get-AuthenticodeSignature $$d).Status -ne $\'Valid$\') {exit 2}"'
  Pop $0
  StrCmp $0 0 0 failed
  DetailPrint "Starting AMD's utility to register the V32 driver. Approve the Windows prompt."
  ClearErrors
  ExecShellWait "runas" "$2\${SAMPLE}" "-H" SW_HIDE
  IfErrors failed
  Call CheckDriver
  StrCmp $0 0 ready
failed:
  DetailPrint "AMD monitoring unavailable. Rustland is installed."
  MessageBox MB_OK|MB_ICONINFORMATION "Rustland is installed. AMD monitoring setup did not finish. Check your connection, SDK version and Windows approvals, then run Setup again. Other features still work." /SD IDOK
  Goto done
ready:
  DetailPrint "Ryzen Master Monitoring SDK and V32 driver detected."
done:
  System::Call 'kernel32::SetEnvironmentVariableW(w "PSModulePath", w r9)'
  SetOutPath "$INSTDIR"
SectionEnd

Function CheckDriver
  nsExec::ExecToStack '"${PS}" -NoProfile -NonInteractive -Command "if ((Get-Service AMDRyzenMasterDriverV32 -ErrorAction SilentlyContinue).Status -ne $\'Running$\') {exit 1}"'
  Pop $0
  Pop $1
FunctionEnd

Function .onInit
  ${IfNot} ${IsNativeAMD64}
    MessageBox MB_ICONSTOP "Rustland Setup requires Windows x64." /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
  ReadRegStr $0 HKLM "HARDWARE\DESCRIPTION\System\CentralProcessor\0" "ProcessorNameString"
  System::Call 'shlwapi::StrStrIW(w r0, w "Ryzen") p.r1'
  ${If} $1 == 0
    SectionSetText ${Ryzen} ""
    !insertmacro UnselectSection ${Ryzen}
  ${EndIf}
FunctionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
 !insertmacro MUI_DESCRIPTION_TEXT ${Base} "Install the island and a Start menu shortcut. Launch at sign-in is on by default. Your existing Rustland preferences are kept."
 !insertmacro MUI_DESCRIPTION_TEXT ${Ryzen} "Download the monitoring SDK from AMD if needed. AMD setup asks for license and administrator approval. Its V32 driver starts with Windows and stays installed if you uninstall Rustland."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  SetRegView 64
  Delete "$INSTDIR\Rustland.exe"
  IfFileExists "$INSTDIR\Rustland.exe" 0 +3
  MessageBox MB_ICONSTOP "Quit Rustland from its tray icon and try uninstalling again." /SD IDOK
  Abort
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Rustland"
  StrCmp $0 '"$INSTDIR\Rustland.exe"' 0 +2
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Rustland"
  Delete "$SMPROGRAMS\Rustland.lnk"
  DeleteRegKey HKCU "${KEY}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
