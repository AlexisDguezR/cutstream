; whisper.cpp and llama.cpp (tools/) need the Microsoft Visual C++ runtime.
; Install it only when it's missing; it asks for admin rights by itself.
!macro NSIS_HOOK_POSTINSTALL
  SetRegView 64
  ReadRegDWORD $0 HKLM "SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64" "Installed"
  SetRegView 32
  ${If} $0 != 1
    DetailPrint "Installing the Microsoft Visual C++ runtime..."
    ExecShellWait "runas" "$INSTDIR\tools\vc_redist.x64.exe" "/install /passive /norestart"
  ${EndIf}
  Delete "$INSTDIR\tools\vc_redist.x64.exe"
!macroend
