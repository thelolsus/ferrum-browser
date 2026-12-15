; Ferrum: после установки регистрируем браузер в Windows (для текущего пользователя),
; чтобы его можно было выбрать в «Параметры → Приложения → Приложения по умолчанию».
!define FERRUM_CLIENT "Software\Clients\StartMenuInternet\Ferrum"
!define FERRUM_CAPS "${FERRUM_CLIENT}\Capabilities"

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "${FERRUM_CLIENT}" "" "Ferrum"
  WriteRegStr HKCU "${FERRUM_CLIENT}\DefaultIcon" "" "$INSTDIR\Ferrum.exe,0"
  WriteRegStr HKCU "${FERRUM_CLIENT}\shell\open\command" "" '"$INSTDIR\Ferrum.exe"'
  WriteRegStr HKCU "${FERRUM_CAPS}" "ApplicationName" "Ferrum"
  WriteRegStr HKCU "${FERRUM_CAPS}" "ApplicationIcon" "$INSTDIR\Ferrum.exe,0"
  WriteRegStr HKCU "${FERRUM_CAPS}" "ApplicationDescription" "Ferrum — Rust browser"
  WriteRegStr HKCU "${FERRUM_CAPS}\URLAssociations" "http" "FerrumURL"
  WriteRegStr HKCU "${FERRUM_CAPS}\URLAssociations" "https" "FerrumURL"
  WriteRegStr HKCU "${FERRUM_CAPS}\FileAssociations" ".html" "FerrumHTML"
  WriteRegStr HKCU "${FERRUM_CAPS}\FileAssociations" ".htm" "FerrumHTML"
  WriteRegStr HKCU "${FERRUM_CAPS}\StartMenu" "StartMenuInternet" "Ferrum"
  WriteRegStr HKCU "Software\RegisteredApplications" "Ferrum" "${FERRUM_CAPS}"

  WriteRegStr HKCU "Software\Classes\FerrumURL" "" "Ferrum URL"
  WriteRegStr HKCU "Software\Classes\FerrumURL" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\FerrumURL\DefaultIcon" "" "$INSTDIR\Ferrum.exe,0"
  WriteRegStr HKCU "Software\Classes\FerrumURL\shell\open\command" "" '"$INSTDIR\Ferrum.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\FerrumHTML" "" "Ferrum HTML"
  WriteRegStr HKCU "Software\Classes\FerrumHTML\DefaultIcon" "" "$INSTDIR\Ferrum.exe,0"
  WriteRegStr HKCU "Software\Classes\FerrumHTML\shell\open\command" "" '"$INSTDIR\Ferrum.exe" "%1"'

  ; Сообщить Проводнику, что список приложений изменился.
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegKey HKCU "${FERRUM_CLIENT}"
  DeleteRegValue HKCU "Software\RegisteredApplications" "Ferrum"
  DeleteRegKey HKCU "Software\Classes\FerrumURL"
  DeleteRegKey HKCU "Software\Classes\FerrumHTML"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend
