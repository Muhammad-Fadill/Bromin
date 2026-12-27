Name "Bromin-Rust"
OutFile "Bromin-Rust-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Bromin-Rust"
RequestExecutionLevel user
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Bromin-Rust"
Section
  SetOutPath $INSTDIR
  File target\release\Bromin-Rust.exe
  CreateShortcut "$DESKTOP\Bromin-Rust.lnk" "$INSTDIR\Bromin-Rust.exe"
  CreateShortcut "$SMPROGRAMS\Bromin-Rust.lnk" "$INSTDIR\Bromin-Rust.exe"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "Bromin-Rust"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd
Section Uninstall
  Delete "$DESKTOP\Bromin-Rust.lnk"
  Delete "$SMPROGRAMS\Bromin-Rust.lnk"
  Delete "$INSTDIR\Bromin-Rust.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${KEY}"
SectionEnd
