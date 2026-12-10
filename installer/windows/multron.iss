#define AppName "Multron Download Manager"
#define AppExe "multron-download-manager.exe"
#define AppPublisher "Multron Community"
#define AppUrl "https://github.com/Multron-Community/Multron-Download-Manager"
#define AppDataId "com.multron.downloadmanager"

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\..\src-tauri\target\release\multron-download-manager.exe"
#endif
#ifndef HelperExe
  #define HelperExe "..\..\src-tauri\target\release\multron-http-helper.exe"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\dist"
#endif

[Setup]
AppId={{7E3C2B1A-4D5F-4B8E-9C1A-6F2D3E4B5A61}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppUrl}
AppSupportURL={#AppUrl}/issues
AppUpdatesURL={#AppUrl}/releases
AppCopyright=© {#AppPublisher}
VersionInfoVersion={#AppVersion}
VersionInfoCompany={#AppPublisher}
VersionInfoDescription={#AppName} Setup
VersionInfoProductName={#AppName}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
LicenseFile=..\..\LICENSE
OutputDir={#OutputDir}
OutputBaseFilename=Multron-Download-Manager-{#AppVersion}-x64-Setup
SetupIconFile=..\..\src-tauri\icons\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ShowLanguageDialog=no
LanguageDetectionMethod=uilanguage
CloseApplications=force
RestartApplications=no
ChangesAssociations=yes
MinVersion=10.0

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "turkish"; MessagesFile: "compiler:Languages\Turkish.isl"
Name: "german"; MessagesFile: "compiler:Languages\German.isl"
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "italian"; MessagesFile: "compiler:Languages\Italian.isl"
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "korean"; MessagesFile: "compiler:Languages\Korean.isl"
Name: "bulgarian"; MessagesFile: "compiler:Languages\Bulgarian.isl"
Name: "catalan"; MessagesFile: "compiler:Languages\Catalan.isl"
Name: "chinesesimplified"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
Name: "chinesetraditional"; MessagesFile: "compiler:Languages\ChineseTraditional.isl"
Name: "czech"; MessagesFile: "compiler:Languages\Czech.isl"
Name: "danish"; MessagesFile: "compiler:Languages\Danish.isl"
Name: "dutch"; MessagesFile: "compiler:Languages\Dutch.isl"
Name: "finnish"; MessagesFile: "compiler:Languages\Finnish.isl"
Name: "hungarian"; MessagesFile: "compiler:Languages\Hungarian.isl"
Name: "lithuanian"; MessagesFile: "compiler:Languages\Lithuanian.isl"
Name: "norwegian"; MessagesFile: "compiler:Languages\Norwegian.isl"
Name: "polish"; MessagesFile: "compiler:Languages\Polish.isl"
Name: "slovak"; MessagesFile: "compiler:Languages\Slovak.isl"
Name: "swedish"; MessagesFile: "compiler:Languages\Swedish.isl"
Name: "thai"; MessagesFile: "compiler:Languages\Thai.isl"
Name: "ukrainian"; MessagesFile: "compiler:Languages\Ukrainian.isl"
Name: "greek"; MessagesFile: "languages\Greek.isl"
Name: "indonesian"; MessagesFile: "languages\Indonesian.isl"
Name: "vietnamese"; MessagesFile: "languages\Vietnamese.isl"
Name: "hindi"; MessagesFile: "languages\Hindi.islu"
Name: "bengali"; MessagesFile: "languages\Bengali.islu"
Name: "malay"; MessagesFile: "languages\Malaysian.isl"
Name: "croatian"; MessagesFile: "languages\Croatian.isl"
Name: "serbian"; MessagesFile: "languages\SerbianCyrillic.isl"
Name: "romanian"; MessagesFile: "languages\Romanian.isl"
Name: "persian"; MessagesFile: "languages\Farsi.isl"
Name: "arabic"; MessagesFile: "compiler:Languages\Arabic.isl"

[CustomMessages]
AssocGroup=File associations:
AssocTorrent=Open .torrent files with Multron Download Manager
AssocMagnet=Open magnet: links with Multron Download Manager
WebView2=Installing Microsoft Edge WebView2 Runtime...
ExtensionFolder=Browser extension folder
ExtensionGroup=Browser extension:
ExtensionAll=Set up the browser extension in all installed browsers
turkish.AssocGroup=Dosya ilişkilendirmeleri:
turkish.AssocTorrent=.torrent dosyalarını Multron Download Manager ile aç
turkish.AssocMagnet=magnet: bağlantılarını Multron Download Manager ile aç
turkish.ExtensionGroup=Tarayıcı eklentisi:
turkish.ExtensionAll=Tarayıcı eklentisini yüklü tüm tarayıcılara kur
turkish.WebView2=Microsoft Edge WebView2 Runtime kuruluyor...
turkish.ExtensionFolder=Tarayıcı eklentisi klasörü
german.AssocGroup=Dateizuordnungen:
german.AssocTorrent=.torrent-Dateien mit Multron Download Manager öffnen
german.AssocMagnet=magnet:-Links mit Multron Download Manager öffnen
german.WebView2=Microsoft Edge WebView2 Runtime wird installiert...
german.ExtensionFolder=Ordner der Browsererweiterung
german.ExtensionGroup=Browsererweiterung:
german.ExtensionAll=Die Erweiterung in allen installierten Browsern einrichten
spanish.AssocGroup=Asociaciones de archivos:
spanish.AssocTorrent=Abrir archivos .torrent con Multron Download Manager
spanish.AssocMagnet=Abrir enlaces magnet: con Multron Download Manager
spanish.WebView2=Instalando Microsoft Edge WebView2 Runtime...
spanish.ExtensionFolder=Carpeta de la extensión del navegador
spanish.ExtensionGroup=Extensión del navegador:
spanish.ExtensionAll=Configurar la extensión en todos los navegadores instalados
french.AssocGroup=Associations de fichiers :
french.AssocTorrent=Ouvrir les fichiers .torrent avec Multron Download Manager
french.AssocMagnet=Ouvrir les liens magnet: avec Multron Download Manager
french.WebView2=Installation de Microsoft Edge WebView2 Runtime...
french.ExtensionFolder=Dossier de l'extension du navigateur
french.ExtensionGroup=Extension de navigateur :
french.ExtensionAll=Configurer l'extension dans tous les navigateurs installés
italian.AssocGroup=Associazioni dei file:
italian.AssocTorrent=Apri i file .torrent con Multron Download Manager
italian.AssocMagnet=Apri i link magnet: con Multron Download Manager
italian.WebView2=Installazione di Microsoft Edge WebView2 Runtime...
italian.ExtensionFolder=Cartella dell'estensione del browser
italian.ExtensionGroup=Estensione del browser:
italian.ExtensionAll=Configura l'estensione in tutti i browser installati
brazilianportuguese.AssocGroup=Associações de arquivos:
brazilianportuguese.AssocTorrent=Abrir arquivos .torrent com o Multron Download Manager
brazilianportuguese.AssocMagnet=Abrir links magnet: com o Multron Download Manager
brazilianportuguese.WebView2=Instalando o Microsoft Edge WebView2 Runtime...
brazilianportuguese.ExtensionFolder=Pasta da extensão do navegador
brazilianportuguese.ExtensionGroup=Extensão do navegador:
brazilianportuguese.ExtensionAll=Configurar a extensão em todos os navegadores instalados
russian.AssocGroup=Сопоставление файлов:
russian.AssocTorrent=Открывать файлы .torrent в Multron Download Manager
russian.AssocMagnet=Открывать ссылки magnet: в Multron Download Manager
russian.WebView2=Установка Microsoft Edge WebView2 Runtime...
russian.ExtensionFolder=Папка расширения браузера
russian.ExtensionGroup=Расширение браузера:
russian.ExtensionAll=Настроить расширение во всех установленных браузерах
japanese.AssocGroup=ファイルの関連付け:
japanese.AssocTorrent=.torrent ファイルを Multron Download Manager で開く
japanese.AssocMagnet=magnet: リンクを Multron Download Manager で開く
japanese.WebView2=Microsoft Edge WebView2 Runtime をインストールしています...
japanese.ExtensionFolder=ブラウザー拡張機能のフォルダー
japanese.ExtensionGroup=ブラウザー拡張機能:
japanese.ExtensionAll=インストール済みのすべてのブラウザーに拡張機能をセットアップする
korean.AssocGroup=파일 연결:
korean.AssocTorrent=.torrent 파일을 Multron Download Manager로 열기
korean.AssocMagnet=magnet: 링크를 Multron Download Manager로 열기
korean.WebView2=Microsoft Edge WebView2 Runtime 설치 중...
korean.ExtensionFolder=브라우저 확장 프로그램 폴더
korean.ExtensionGroup=브라우저 확장 프로그램:
korean.ExtensionAll=설치된 모든 브라우저에 확장 프로그램 설정
bulgarian.AssocGroup=Асоциации на файлове:
bulgarian.AssocTorrent=Отваряне на .torrent файлове с Multron Download Manager
bulgarian.AssocMagnet=Отваряне на линкове от типа magnet: с Multron Download Manager
bulgarian.WebView2=Инсталиране на Microsoft Edge WebView2 Runtime...
bulgarian.ExtensionFolder=Папка с разширения за браузъра
bulgarian.ExtensionGroup=Разширение за браузър:
bulgarian.ExtensionAll=Настройване на разширението във всички инсталирани браузъри
catalan.AssocGroup=Associacions de fitxers:
catalan.AssocTorrent=Obre els fitxers .torrent amb Multron Download Manager
catalan.AssocMagnet=Obre els enllaços magnet: amb Multron Download Manager
catalan.WebView2=Instal·lant Microsoft Edge WebView2 Runtime...
catalan.ExtensionFolder=Carpeta de l'extensió del navegador
catalan.ExtensionGroup=Extensió de navegador:
catalan.ExtensionAll=Configura l'extensió a tots els navegadors instal·lats
chinesesimplified.AssocGroup=文件关联：
chinesesimplified.AssocTorrent=使用 Multron Download Manager 打开 .torrent 文件
chinesesimplified.AssocMagnet=使用 Multron Download Manager 打开 magnet:链接
chinesesimplified.WebView2=正在安装 Microsoft Edge WebView2 Runtime...
chinesesimplified.ExtensionFolder=浏览器扩展程序文件夹
chinesesimplified.ExtensionGroup=浏览器扩展：
chinesesimplified.ExtensionAll=在所有已安装的浏览器中设置浏览器扩展
chinesetraditional.AssocGroup=檔案關聯：
chinesetraditional.AssocTorrent=使用 Multron Download Manager 開啟 .torrent 檔案
chinesetraditional.AssocMagnet=使用 Multron Download Manager 開啟 magnet: 連結
chinesetraditional.WebView2=正在安裝 Microsoft Edge WebView2 Runtime...
chinesetraditional.ExtensionFolder=瀏覽器擴充功能資料夾
chinesetraditional.ExtensionGroup=瀏覽器擴充功能：
chinesetraditional.ExtensionAll=在所有已安裝的瀏覽器中設定瀏覽器擴充功能
czech.AssocGroup=Přiřazení souborů:
czech.AssocTorrent=Otevřete soubory .torrent pomocí programu Multron Download Manager
czech.AssocMagnet=Otevřete odkazy typu magnet: pomocí programu Multron Download Manager
czech.WebView2=Instalace prostředí Microsoft Edge WebView2 Runtime...
czech.ExtensionFolder=Složka rozšíření prohlížeče
czech.ExtensionGroup=Rozšíření prohlížeče:
czech.ExtensionAll=Nastavit rozšíření ve všech nainstalovaných prohlížečích
danish.AssocGroup=Filtilknytninger:
danish.AssocTorrent=Åbn .torrent-filer med Multron Download Manager
danish.AssocMagnet=Åbn magnet:-links med Multron Download Manager
danish.WebView2=Microsoft Edge WebView2 Runtime installeres...
danish.ExtensionFolder=Mappe til browserudvidelser
danish.ExtensionGroup=Browserudvidelse:
danish.ExtensionAll=Konfigurer udvidelsen i alle installerede browsere
dutch.AssocGroup=Bestandsassociaties:
dutch.AssocTorrent=.torrent-bestanden openen met Multron Download Manager
dutch.AssocMagnet=magnet:-links openen met Multron Download Manager
dutch.WebView2=Microsoft Edge WebView2 Runtime wordt geïnstalleerd...
dutch.ExtensionFolder=Map met browserextensies
dutch.ExtensionGroup=Browserextensie:
dutch.ExtensionAll=De extensie in alle geïnstalleerde browsers instellen
finnish.AssocGroup=Tiedostoyhdistykset:
finnish.AssocTorrent=.torrent-tiedostojen avaaminen Multron Download Manager -ohjelmalla
finnish.AssocMagnet=magnet:linkkien avaaminen Multron Download Manager -ohjelmalla
finnish.WebView2=Microsoft Edge WebView2 Runtime -ohjelman asennus...
finnish.ExtensionFolder=Selaimen laajennusten kansio
finnish.ExtensionGroup=Selainlaajennus:
finnish.ExtensionAll=Määritä laajennus kaikissa asennetuissa selaimissa
hungarian.AssocGroup=Fájl társítások:
hungarian.AssocTorrent=.torrent-fájlok megnyitása a Multron Download Manager segítségével
hungarian.AssocMagnet=magnet:-linkek megnyitása a Multron Download Manager segítségével
hungarian.WebView2=Microsoft Edge WebView2 Runtime telepítése...
hungarian.ExtensionFolder=Böngészőbővítmények mappája
hungarian.ExtensionGroup=Böngészőbővítmény:
hungarian.ExtensionAll=A bővítmény beállítása az összes telepített böngészőben
lithuanian.AssocGroup=Failų susiejimai:
lithuanian.AssocTorrent=Atidarykite .torrent failus naudodami Multron Download Manager
lithuanian.AssocMagnet=Atidarykite magnet: nuorodas naudodami Multron Download Manager
lithuanian.WebView2=Įdiegiama Microsoft Edge WebView2 Runtime...
lithuanian.ExtensionFolder=Naršyklės plėtinių aplankas
lithuanian.ExtensionGroup=Naršyklės plėtinys:
lithuanian.ExtensionAll=Nustatyti plėtinį visose įdiegtose naršyklėse
norwegian.AssocGroup=Filtilknytninger:
norwegian.AssocTorrent=Åpne .torrent-filer med Multron Download Manager
norwegian.AssocMagnet=Åpne magnet:-lenker med Multron Download Manager
norwegian.WebView2=Installerer Microsoft Edge WebView2 Runtime...
norwegian.ExtensionFolder=Mappe for nettleserutvidelser
norwegian.ExtensionGroup=Nettleserutvidelse:
norwegian.ExtensionAll=Konfigurer utvidelsen i alle installerte nettlesere
polish.AssocGroup=Skojarzenia plików:
polish.AssocTorrent=Otwieraj pliki .torrent za pomocą programu Multron Download Manager
polish.AssocMagnet=Otwieraj linki typu magnet: za pomocą programu Multron Download Manager
polish.WebView2=Instalowanie środowiska uruchomieniowego Microsoft Edge WebView2 Runtime...
polish.ExtensionFolder=Folder rozszerzeń przeglądarki
polish.ExtensionGroup=Rozszerzenie przeglądarki:
polish.ExtensionAll=Skonfiguruj rozszerzenie we wszystkich zainstalowanych przeglądarkach
slovak.AssocGroup=Priradenia súborov:
slovak.AssocTorrent=Otvorte súbory .torrent pomocou programu Multron Download Manager
slovak.AssocMagnet=Otvorte odkazy typu magnet: pomocou programu Multron Download Manager
slovak.WebView2=Inštalácia prostredia Microsoft Edge WebView2 Runtime...
slovak.ExtensionFolder=Zložka s rozšíreniami prehliadača
slovak.ExtensionGroup=Rozšírenie prehliadača:
slovak.ExtensionAll=Nastaviť rozšírenie vo všetkých nainštalovaných prehliadačoch
swedish.AssocGroup=Filassociationer:
swedish.AssocTorrent=Öppna .torrent-filer med Multron Download Manager
swedish.AssocMagnet=Öppna magnet:länkar med Multron Download Manager
swedish.WebView2=Microsoft Edge WebView2 Runtime installeras...
swedish.ExtensionFolder=Mapp för webbläsartillägg
swedish.ExtensionGroup=Webbläsartillägg:
swedish.ExtensionAll=Konfigurera tillägget i alla installerade webbläsare
thai.AssocGroup=การเชื่อมโยงไฟล์:
thai.AssocTorrent=เปิดไฟล์ .torrent ด้วย Multron Download Manager
thai.AssocMagnet=เปิดลิงก์ magnet: ด้วย Multron Download Manager
thai.WebView2=กำลังติดตั้ง Microsoft Edge WebView2 Runtime...
thai.ExtensionFolder=โฟลเดอร์ส่วนขยายเบราว์เซอร์
thai.ExtensionGroup=ส่วนขยายเบราว์เซอร์:
thai.ExtensionAll=ตั้งค่าส่วนขยายในเบราว์เซอร์ทั้งหมดที่ติดตั้งไว้
ukrainian.AssocGroup=Асоціації файлів:
ukrainian.AssocTorrent=Відкривайте файли .torrent за допомогою Multron Download Manager
ukrainian.AssocMagnet=Відкривати посилання типу magnet: за допомогою Multron Download Manager
ukrainian.WebView2=Встановлення Microsoft Edge WebView2 Runtime...
ukrainian.ExtensionFolder=Папка розширень браузера
ukrainian.ExtensionGroup=Розширення браузера:
ukrainian.ExtensionAll=Налаштувати розширення в усіх установлених браузерах
greek.AssocGroup=Συσχετίσεις αρχείων:
greek.AssocTorrent=Ανοίξτε αρχεία .torrent με το Multron Download Manager
greek.AssocMagnet=Άνοιγμα συνδέσμων τύπου magnet: με το Multron Download Manager
greek.WebView2=Εγκατάσταση του Microsoft Edge WebView2 Runtime...
greek.ExtensionFolder=Φάκελος επεκτάσεων του προγράμματος περιήγησης
greek.ExtensionGroup=Επέκταση προγράμματος περιήγησης:
greek.ExtensionAll=Ρύθμιση της επέκτασης σε όλα τα εγκατεστημένα προγράμματα περιήγησης
indonesian.AssocGroup=Asosiasi file:
indonesian.AssocTorrent=Buka berkas .torrent dengan Multron Download Manager
indonesian.AssocMagnet=Buka tautan magnet: dengan Multron Download Manager
indonesian.WebView2=Menginstal Microsoft Edge WebView2 Runtime...
indonesian.ExtensionFolder=Folder ekstensi browser
indonesian.ExtensionGroup=Ekstensi browser:
indonesian.ExtensionAll=Siapkan ekstensi di semua browser yang terpasang
vietnamese.AssocGroup=Liên kết tệp:
vietnamese.AssocTorrent=Mở các tệp .torrent bằng Multron Download Manager
vietnamese.AssocMagnet=Mở các liên kết magnet: bằng Multron Download Manager
vietnamese.WebView2=Đang cài đặt Microsoft Edge WebView2 Runtime...
vietnamese.ExtensionFolder=Thư mục tiện ích mở rộng trình duyệt
vietnamese.ExtensionGroup=Tiện ích trình duyệt:
vietnamese.ExtensionAll=Thiết lập tiện ích trong tất cả trình duyệt đã cài đặt
hindi.AssocGroup=फ़ाइल एसोसिएशन:
hindi.AssocTorrent=.torrent फ़ाइलों को Multron Download Manager के साथ खोलें
hindi.AssocMagnet=magnet: लिंक को Multron Download Manager के साथ खोलें
hindi.WebView2=Microsoft Edge WebView2 Runtime स्थापित कर रहा है...
hindi.ExtensionFolder=ब्राउज़र एक्सटेंशन फ़ोल्डर
hindi.ExtensionGroup=ब्राउज़र एक्सटेंशन:
hindi.ExtensionAll=सभी इंस्टॉल किए गए ब्राउज़र में एक्सटेंशन सेट अप करें
bengali.AssocGroup=ফাইল অ্যাসোসিয়েশনসমূহ:
bengali.AssocTorrent=.torrent ফাইলগুলো Multron Download Manager দিয়ে খুলুন
bengali.AssocMagnet=magnet: লিঙ্কগুলি Multron Download Manager দিয়ে খুলুন
bengali.WebView2=Microsoft Edge WebView2 Runtime ইনস্টল হচ্ছে...
bengali.ExtensionFolder=ব্রাউজার এক্সটেনশন ফোল্ডার
bengali.ExtensionGroup=ব্রাউজার এক্সটেনশন:
bengali.ExtensionAll=ইনস্টল করা সব ব্রাউজারে ব্রাউজার এক্সটেনশন সেট আপ করুন
malay.AssocGroup=Perkongsian fail:
malay.AssocTorrent=Buka fail .torrent dengan Multron Download Manager
malay.AssocMagnet=Buka pautan magnet: dengan Multron Download Manager
malay.WebView2=Memasang Microsoft Edge WebView2 Runtime...
malay.ExtensionFolder=Folder sambungan pelayar
malay.ExtensionGroup=Panjangan pelayar:
malay.ExtensionAll=Sediakan panjangan dalam semua pelayar yang dipasang
croatian.AssocGroup=Povezivanja datoteka:
croatian.AssocTorrent=Otvorite .torrent datoteke pomoću Multron Download Manager
croatian.AssocMagnet=Otvorite poveznice magnet: s Multron Download Manager
croatian.WebView2=Instalacija Microsoft Edge WebView2 Runtime...
croatian.ExtensionFolder=Mapa proširenja preglednika
croatian.ExtensionGroup=Proširenje preglednika:
croatian.ExtensionAll=Postavi proširenje u svim instaliranim preglednicima
serbian.AssocGroup=Асоцијације датотека:
serbian.AssocTorrent=Отворите .torrent фајлове помоћу Multron Download Manager
serbian.AssocMagnet=Отворите линкове magnet: помоћу Multron Download Manager
serbian.WebView2=Инсталирање Microsoft Edge WebView2 Runtime...
serbian.ExtensionFolder=Фолдер прегледачке екстензије
serbian.ExtensionGroup=Проширење прегледача:
serbian.ExtensionAll=Подеси проширење у свим инсталираним прегледачима
romanian.AssocGroup=Asocieri de fișiere:
romanian.AssocTorrent=Deschideți fișierele .torrent cu Multron Download Manager
romanian.AssocMagnet=Deschideți linkurile de tip magnet: cu Multron Download Manager
romanian.WebView2=Se instalează Microsoft Edge WebView2 Runtime...
romanian.ExtensionFolder=Dosarul extensiilor browserului
romanian.ExtensionGroup=Extensie de browser:
romanian.ExtensionAll=Configurează extensia în toate browserele instalate
persian.AssocGroup=ارتباط فایل‌ها:
persian.AssocTorrent=فایل‌های .torrent را با Multron Download Manager باز کنید
persian.AssocMagnet=لینک‌های magnet: را با Multron Download Manager باز کنید
persian.WebView2=در حال نصب Microsoft Edge WebView2 Runtime...
persian.ExtensionFolder=پوشهٔ افزونهٔ مرورگر
persian.ExtensionGroup=افزونه مرورگر:
persian.ExtensionAll=راه‌اندازی افزونه در همه مرورگرهای نصب‌شده
arabic.AssocGroup=اقترانات الملفات:
arabic.AssocTorrent=فتح ملفات .torrent باستخدام Multron Download Manager
arabic.AssocMagnet=فتح روابط magnet: باستخدام Multron Download Manager
arabic.WebView2=جارٍ تثبيت Microsoft Edge WebView2 Runtime...
arabic.ExtensionFolder=مجلد إضافة المتصفح
arabic.ExtensionGroup=إضافة المتصفح:
arabic.ExtensionAll=إعداد إضافة المتصفح في جميع المتصفحات المثبتة

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: checkedonce
Name: "torrentassoc"; Description: "{cm:AssocTorrent}"; GroupDescription: "{cm:AssocGroup}"
Name: "magnetassoc"; Description: "{cm:AssocMagnet}"; GroupDescription: "{cm:AssocGroup}"; Flags: unchecked
Name: "extensionall"; Description: "{cm:ExtensionAll}"; GroupDescription: "{cm:ExtensionGroup}"
Name: "autostart"; Description: "{cm:AutoStartProgram,{#AppName}}"; GroupDescription: "{cm:AutoStartProgramGroupDescription}"; Flags: unchecked

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion
Source: "{#HelperExe}"; DestDir: "{app}"; DestName: "multron-http-helper.exe"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE-EXCEPTION.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\lang\*.ini"; DestDir: "{app}\lang"; Flags: ignoreversion
Source: "..\..\extension\*"; DestDir: "{app}\browser-extension"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\..\extension-build\firefox\*"; DestDir: "{app}\browser-extension-firefox"; Flags: ignoreversion recursesubdirs createallsubdirs
#ifdef WebView2Bootstrapper
Source: "{#WebView2Bootstrapper}"; DestDir: "{tmp}"; DestName: "MicrosoftEdgeWebview2Setup.exe"; Flags: deleteafterinstall; Check: NeedsWebView2
#endif

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{group}\{cm:ExtensionFolder}"; Filename: "{app}\browser-extension"
Name: "{group}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\Classes\.torrent\OpenWithProgids"; ValueType: string; ValueName: "Multron.Torrent"; ValueData: ""; Flags: uninsdeletevalue; Tasks: torrentassoc
Root: HKA; Subkey: "Software\Classes\.torrent"; ValueType: string; ValueName: ""; ValueData: "Multron.Torrent"; Flags: uninsdeletevalue; Tasks: torrentassoc
Root: HKA; Subkey: "Software\Classes\Multron.Torrent"; ValueType: string; ValueName: ""; ValueData: "BitTorrent file"; Flags: uninsdeletekey; Tasks: torrentassoc
Root: HKA; Subkey: "Software\Classes\Multron.Torrent\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExe},0"; Tasks: torrentassoc
Root: HKA; Subkey: "Software\Classes\Multron.Torrent\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""; Tasks: torrentassoc
Root: HKA; Subkey: "Software\Classes\magnet"; ValueType: string; ValueName: ""; ValueData: "URL:Magnet link"; Flags: uninsdeletekey; Tasks: magnetassoc
Root: HKA; Subkey: "Software\Classes\magnet"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""; Tasks: magnetassoc
Root: HKA; Subkey: "Software\Classes\magnet\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExe},0"; Tasks: magnetassoc
Root: HKA; Subkey: "Software\Classes\magnet\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""; Tasks: magnetassoc
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#AppName}"; ValueData: """{app}\{#AppExe}"" --minimized"; Flags: uninsdeletevalue; Tasks: autostart
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "{#AppName}"; Flags: uninsdeletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Google\Chrome\NativeMessagingHosts\com.multron.downloadmanager"; Flags: uninsdeletekey dontcreatekey
Root: HKCU; Subkey: "Software\Chromium\NativeMessagingHosts\com.multron.downloadmanager"; Flags: uninsdeletekey dontcreatekey
Root: HKCU; Subkey: "Software\Microsoft\Edge\NativeMessagingHosts\com.multron.downloadmanager"; Flags: uninsdeletekey dontcreatekey
Root: HKCU; Subkey: "Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\com.multron.downloadmanager"; Flags: uninsdeletekey dontcreatekey
Root: HKCU; Subkey: "Software\Vivaldi\NativeMessagingHosts\com.multron.downloadmanager"; Flags: uninsdeletekey dontcreatekey
Root: HKCU; Subkey: "Software\Mozilla\NativeMessagingHosts\com.multron.downloadmanager"; Flags: uninsdeletekey dontcreatekey

[Run]
#ifdef WebView2Bootstrapper
Filename: "{tmp}\MicrosoftEdgeWebview2Setup.exe"; Parameters: "/silent /install"; StatusMsg: "{cm:WebView2}"; Check: NeedsWebView2; Flags: waituntilterminated
#endif
Filename: "{app}\{#AppExe}"; Parameters: "--setup-extensions"; Tasks: extensionall; Flags: nowait skipifsilent runasoriginaluser
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent shellexec
Filename: "{app}\{#AppExe}"; Flags: nowait; Check: WizardSilent and RelaunchRequested

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/IM {#AppExe} /F"; Flags: runhidden; RunOnceId: "StopMultron"

[UninstallDelete]
Type: filesandordirs; Name: "{app}\browser-extension"
Type: filesandordirs; Name: "{app}\browser-extension-firefox"
Type: filesandordirs; Name: "{userappdata}\{#AppDataId}"
Type: filesandordirs; Name: "{localappdata}\{#AppDataId}"
Type: dirifempty; Name: "{app}"

[Code]
function RelaunchRequested: Boolean;
begin
  Result := ExpandConstant('{param:relaunch|0}') = '1';
end;

const
  WebView2Key = 'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

function HasWebView2(RootKey: Integer; SubKey: String): Boolean;
var
  Version: String;
begin
  Result := RegQueryStringValue(RootKey, SubKey, 'pv', Version) and (Version <> '') and (Version <> '0.0.0.0');
end;

function NeedsWebView2: Boolean;
begin
  Result := not (HasWebView2(HKLM, 'SOFTWARE\WOW6432Node\' + WebView2Key)
    or HasWebView2(HKLM, 'SOFTWARE\' + WebView2Key)
    or HasWebView2(HKCU, 'Software\' + WebView2Key));
end;
