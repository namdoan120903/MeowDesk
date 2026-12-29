; Installs MeowDesk for the current user, without asking anything, and starts it.
; Usage: makensis -DVERSION=0.4.0 -DPROGRAM=meodesk.exe -DRESULT=setup.exe installer.nsi
; Relative paths start at the folder of this file.

Unicode true
Name "MeowDesk"
OutFile "${RESULT}"
Icon "..\..\assets\icon.ico"
UninstallIcon "..\..\assets\icon.ico"
InstallDir "$LOCALAPPDATA\Programs\MeowDesk"
RequestExecutionLevel user
SetCompressor /SOLID lzma
AutoCloseWindow true
ShowInstDetails nevershow
ShowUninstDetails nevershow

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "MeowDesk"
VIAddVersionKey "FileDescription" "MeowDesk Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MIT License"

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\MeowDesk"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"

Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

; Asks the running app to save and quit, and gives it five seconds.
!macro CloseApp
  StrCpy $1 0
  ${Do}
    FindWindow $0 "MeoDeskNative"
    ${If} $0 = 0
    ${OrIf} $1 >= 50
      ${Break}
    ${EndIf}
    System::Call "user32::PostMessage(p r0, i ${WM_CLOSE}, p 0, p 0)"
    Sleep 100
    IntOp $1 $1 + 1
  ${Loop}
  ; The window goes away up to a few seconds before the program ends, and Windows keeps the file
  ; locked until then.
  StrCpy $1 0
  ${DoWhile} ${FileExists} "$INSTDIR\meodesk.exe"
    ClearErrors
    FileOpen $0 "$INSTDIR\meodesk.exe" a
    ${IfNot} ${Errors}
      FileClose $0
      ${Break}
    ${EndIf}
    ${If} $1 >= 100
      ${Break}
    ${EndIf}
    Sleep 100
    IntOp $1 $1 + 1
  ${Loop}
!macroend

!include LogicLib.nsh
!include WinMessages.nsh

Section
  !insertmacro CloseApp
  SetOutPath "$INSTDIR"
  File "/oname=meodesk.exe" "${PROGRAM}"
  File "/oname=LICENSE.txt" "..\..\LICENSE"
  File "/oname=Fredoka-OFL.txt" "..\..\assets\fonts\OFL.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\MeowDesk.lnk" "$INSTDIR\meodesk.exe"

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "MeowDesk"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\meodesk.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "MeowDesk"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Function .onInstSuccess
  Exec '"$INSTDIR\meodesk.exe"'
FunctionEnd

; Keeps the settings and the counts, in case the user comes back.
Section "Uninstall"
  !insertmacro CloseApp
  ReadRegStr $0 HKCU "${RUN_KEY}" "MeoDeskNative"
  ${If} $0 == '"$INSTDIR\meodesk.exe"'
    DeleteRegValue HKCU "${RUN_KEY}" "MeoDeskNative"
  ${EndIf}
  Delete "$SMPROGRAMS\MeowDesk.lnk"
  Delete "$INSTDIR\meodesk.exe"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\Fredoka-OFL.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
