<div align="center">

<img src=".github/assets/Multron_Download_Manager_logo.png" alt="Multron Download Manager logosu" width="140" />

# Multron Download Manager

### Dosyalar, videolar ve torrentler için hızlı indirme — tek ve hafif bir uygulamada

Çoklu bağlantılı indirme · YouTube ve 1.800'den fazla siteden 12K'ya kadar video · yerleşik BitTorrent istemcisi<br>
Chrome, Edge, Brave, Opera, Vivaldi ve Firefox için tarayıcı eklentisi · Windows, macOS ve Linux · 37 dil

[English](README.md) · **Türkçe**

<br>

[![Son sürüm](https://img.shields.io/github/v/release/Multron-Community/Multron-Download-Manager?style=flat-square&label=s%C3%BCr%C3%BCm&color=2ea44f&logo=github&logoColor=white)](https://github.com/Multron-Community/Multron-Download-Manager/releases/latest)
[![Toplam indirme](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2FMultron-Community%2FMultron-Download-Manager%2Fbadges%2Ftotal.json&style=flat-square&label=toplam%20indirme&logo=data%3Aimage%2Fsvg%2Bxml%3Bbase64%2CPHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI%2BPHBhdGggZmlsbD0iI2ZmZiIgZD0iTTUgMjBoMTR2LTJINXYyek0xOSA5aC00VjNIOXY2SDVsNyA3IDctN3oiLz48L3N2Zz4%3D)](https://github.com/Multron-Community/Multron-Download-Manager/releases)
[![GitHub indirmeleri](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2FMultron-Community%2FMultron-Download-Manager%2Fbadges%2Fgithub.json&style=flat-square&label=GitHub%20indirme)](https://github.com/Multron-Community/Multron-Download-Manager/releases)
[![SourceForge indirmeleri](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2FMultron-Community%2FMultron-Download-Manager%2Fbadges%2Fsourceforge.json&style=flat-square)](https://sourceforge.net/projects/multron-download-manager/files/)
[![Uygulama içi güncellemeler](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2FMultron-Community%2FMultron-Download-Manager%2Fbadges%2Fupdates.json&style=flat-square&label=g%C3%BCncelleme&logo=data%3Aimage%2Fsvg%2Bxml%3Bbase64%2CPHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI%2BPHBhdGggZmlsbD0iI2ZmZiIgZD0iTTEyIDRWMUw4IDVsNCA0VjZjMy4zMSAwIDYgMi42OSA2IDYgMCAxLjAxLS4yNSAxLjk3LS43IDIuOGwxLjQ2IDEuNDZDMTkuNTQgMTUuMDMgMjAgMTMuNTcgMjAgMTJjMC00LjQyLTMuNTgtOC04LTh6bTAgMTRjLTMuMzEgMC02LTIuNjktNi02IDAtMS4wMS4yNS0xLjk3LjctMi44TDUuMjQgNy43NEM0LjQ2IDguOTcgNCAxMC40MyA0IDEyYzAgNC40MiAzLjU4IDggOCA4djNsNC00LTQtNHYzeiIvPjwvc3ZnPg%3D%3D)](https://github.com/Multron-Community/Multron-Download-Manager/releases)
[![Snap Store](https://img.shields.io/snapcraft/v/multron-download-manager/latest/stable?style=flat-square&logo=snapcraft&logoColor=white&label=snap)](https://snapcraft.io/multron-download-manager)

[![CI](https://img.shields.io/github/actions/workflow/status/Multron-Community/Multron-Download-Manager/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white)](https://github.com/Multron-Community/Multron-Download-Manager/actions/workflows/ci.yml)
[![Lisans](https://img.shields.io/badge/lisans-GPL--3.0--or--later-0078D4?style=flat-square&logo=data%3Aimage%2Fsvg%2Bxml%3Bbase64%2CPHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI%2BPHBhdGggZmlsbD0iI2ZmZiIgZD0iTTEgMjFoMTJ2Mkgxek01LjI0NSA4LjA3bDIuODMtMi44MjcgMTQuMTQgMTQuMTQyLTIuODI4IDIuODI4ek0xMi4zMTcgMWw1LjY1NyA1LjY1Ni0yLjgzIDIuODMtNS42NTQtNS42NnpNMy44MjUgOS40ODVsNS42NTcgNS42NTctMi44MjggMi44MjgtNS42NTctNS42NTd6Ii8%2BPC9zdmc%2B)](#lisans)
[![Platformlar](https://img.shields.io/badge/platformlar-Windows%20%7C%20macOS%20%7C%20Linux-555?style=flat-square&logo=data%3Aimage%2Fsvg%2Bxml%3Bbase64%2CPHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI%2BPHBhdGggZmlsbD0iI2ZmZiIgZD0iTTIwIDE4YzEuMSAwIDEuOTktLjkgMS45OS0yTDIyIDZjMC0xLjEtLjktMi0yLTJINGMtMS4xIDAtMiAuOS0yIDJ2MTBjMCAxLjEuOSAyIDIgMkgwdjJoMjR2LTJoLTR6TTQgNmgxNnYxMEg0VjZ6Ii8%2BPC9zdmc%2B)](#kurulum)
[![Diller](https://img.shields.io/badge/diller-37-8250df?style=flat-square&logo=data%3Aimage%2Fsvg%2Bxml%3Bbase64%2CPHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI%2BPHBhdGggZmlsbD0iI2ZmZiIgZD0iTTEyLjg3IDE1LjA3bC0yLjU0LTIuNTEuMDMtLjAzYzEuNzQtMS45NCAyLjk4LTQuMTcgMy43MS02LjUzSDE3VjRoLTdWMkg4djJIMXYxLjk5aDExLjE3QzExLjUgNy45MiAxMC40NCA5Ljc1IDkgMTEuMzUgOC4wNyAxMC4zMiA3LjMgOS4xOSA2LjY5IDhoLTJjLjczIDEuNjMgMS43MyAzLjE3IDIuOTggNC41NmwtNS4wOSA1LjAyTDQgMTlsNS01IDMuMTEgMy4xMS43Ni0yLjA0ek0xOC41IDEwaC0yTDEyIDIyaDJsMS4xMi0zaDQuNzVMMjEgMjJoMmwtNC41LTEyem0tMi42MiA3bDEuNjItNC4zM0wxOS4xMiAxN2gtMy4yNHoiLz48L3N2Zz4%3D)](#çeviri-yapma)
[![Multron Cloud](https://img.shields.io/website?url=https%3A%2F%2Fapi.viruskov.com%2Fhealth&style=flat-square&label=Multron%20Cloud&up_message=%C3%A7evrimi%C3%A7i&down_message=%C3%A7evrimd%C4%B1%C5%9F%C4%B1&up_color=2ea44f&down_color=e5534b&logo=data%3Aimage%2Fsvg%2Bxml%3Bbase64%2CPHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI%2BPHBhdGggZmlsbD0iI2ZmZiIgZD0iTTE5LjM1IDEwLjA0QzE4LjY3IDYuNTkgMTUuNjQgNCAxMiA0IDkuMTEgNCA2LjYgNS42NCA1LjM1IDguMDQgMi4zNCA4LjM2IDAgMTAuOTEgMCAxNGMwIDMuMzEgMi42OSA2IDYgNmgxM2MyLjc2IDAgNS0yLjI0IDUtNSAwLTIuNjQtMi4wNS00Ljc4LTQuNjUtNC45NnoiLz48L3N2Zz4%3D)](https://github.com/HydraDragonAntivirus/)

[![Rust](https://img.shields.io/badge/rust-2021_edition-DEA584?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?style=flat-square&logo=tauri&logoColor=white)](https://v2.tauri.app/)
[![Svelte](https://img.shields.io/badge/Svelte-5-FF3E00?style=flat-square&logo=svelte&logoColor=white)](https://svelte.dev/)
[![Tailwind CSS](https://img.shields.io/badge/Tailwind_CSS-v4-06B6D4?style=flat-square&logo=tailwindcss&logoColor=white)](https://tailwindcss.com/)
[![Discord](https://img.shields.io/badge/Discord-kat%C4%B1l-5865F2?style=flat-square&logo=discord&logoColor=white)](https://discord.gg/xXmQw3MUAR)
[![Sponsorlar](https://img.shields.io/badge/sponsorlar-1-FF424D?style=flat-square&logo=patreon&logoColor=white)](#sponsorlar)

<br>

<img src="docs/screenshots/Downloads-tr.png" alt="Multron Download Manager: yerleşik arka plan üzerinde koyu temada Türkçe indirme listesi" width="900" />

<br><br>

<a href="#kurulum"><img src=".github/assets/os-support.svg" alt="Windows 10, Windows 11, macOS, Ubuntu, Debian, Linux Mint, Fedora, openSUSE, Arch Linux ve Gentoo üzerinde çalışır" width="820"></a>

<br><br>

<a href="https://github.com/Multron-Community/Multron-Download-Manager/releases/latest"><img src="https://img.shields.io/badge/%C4%B0ndir-Windows-0078D4?style=for-the-badge&logo=data%3Aimage%2Fsvg%2Bxml%3Bbase64%2CPHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI%2BPHBhdGggZmlsbD0iI2ZmZiIgZD0iTTAgMGgxMS40djExLjRIMHpNMTIuNiAwSDI0djExLjRIMTIuNnpNMCAxMi42aDExLjRWMjRIMHpNMTIuNiAxMi42SDI0VjI0SDEyLjZ6Ii8%2BPC9zdmc%2B" alt="Windows için indir" height="38"></a>&nbsp;
<a href="https://github.com/Multron-Community/Multron-Download-Manager/releases/latest"><img src="https://img.shields.io/badge/%C4%B0ndir-macOS-6E7681?style=for-the-badge&logo=apple&logoColor=white" alt="macOS için indir" height="38"></a>&nbsp;
<a href="https://github.com/Multron-Community/Multron-Download-Manager/releases/latest"><img src="https://img.shields.io/badge/%C4%B0ndir-Linux-E95420?style=for-the-badge&logo=linux&logoColor=white" alt="Linux için indir" height="38"></a>

<a href="#mağazalar-ve-paket-yöneticileri"><img src="https://img.shields.io/badge/winget_·_Scoop_·_Chocolatey_·_Homebrew-kur-2b2b2b?style=for-the-badge" alt="Paket yöneticileri" height="38"></a>

<br>

<a href="https://chromewebstore.google.com/detail/hgkcmkfmkomikbfpgihbmilcbmbejlme"><img src=".github/assets/badges/chrome.png" alt="Chrome Web Mağazası'nda" height="48"></a>&nbsp;
<a href="https://microsoftedge.microsoft.com/addons/search/Multron%20Download%20Manager"><img src=".github/assets/badges/edge.png" alt="Microsoft Edge'den edinin" height="48"></a>&nbsp;
<a href="https://addons.mozilla.org/firefox/addon/multron-download-manager/"><img src=".github/assets/badges/firefox.png" alt="Firefox eklentisini edinin" height="48"></a>

<a href="https://apps.microsoft.com/detail/9P9VVK151GXG"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/badges/microsoft-store-dark.svg"><img src=".github/assets/badges/microsoft-store-light.svg" alt="Microsoft Store'dan edinin" width="197"></picture></a>&nbsp;
<a href="https://snapcraft.io/multron-download-manager"><picture><source media="(prefers-color-scheme: dark)" srcset="https://snapcraft.io/en/dark/install.svg"><img src="https://snapcraft.io/en/light/install.svg" alt="Snap Store'dan edinin" height="48"></picture></a>

<br>

**[Hızlı başlangıç](#hızlı-başlangıç)** &nbsp;·&nbsp; **[Kurulum](#kurulum)** &nbsp;·&nbsp; **[Özellikler](#özellikler)** &nbsp;·&nbsp; **[Karşılaştırma](#karşılaştırma)** &nbsp;·&nbsp; **[Tarayıcı eklentisi](#tarayıcı-eklentisi)** &nbsp;·&nbsp; **[Komut satırı](#komut-satırı)** &nbsp;·&nbsp; **[Güvenlik ve gizlilik](#güvenlik-ve-gizlilik)** &nbsp;·&nbsp; **[Perde arkası](#perde-arkası)** &nbsp;·&nbsp; **[Geliştiriciler için](#geliştiriciler-için)** &nbsp;·&nbsp; **[Çeviri yapma](#çeviri-yapma)** &nbsp;·&nbsp; **[SSS](#sık-sorulan-sorular)** &nbsp;·&nbsp; **[Lisans](#lisans)**

</div>

<br>

<table>
  <tr>
    <td width="33%" valign="top">
      <h3>⚡ Hızlı</h3>
      Her dosya varsayılan olarak 8 bağlantıya bölünür (100'e kadar) ve daha hızlı olacaksa kendiliğinden yeni bağlantılar eklenir. Erken biten bağlantılar en yavaş parçaları devralır, takılan bağlantılar yeniden açılır ve indirmeler duraklatma, çökme ya da ağ değişikliğinden sonra kaldığı yerden devam eder.
    </td>
    <td width="33%" valign="top">
      <h3>🎬 Her video</h3>
      YouTube, Instagram, X, TikTok, Reddit, Twitch, SoundCloud ve 1.800'den fazla site; 12K'ya kadar her kalitede MP4, MKV, WebM veya MOV olarak ya da yalnızca ses olarak MP3, FLAC ve daha fazlası — her kalitenin boyutu önceden gösterilir.
    </td>
    <td width="33%" valign="top">
      <h3>🧲 Yerleşik torrent</h3>
      Tam bir torrent istemcisi gibi kendi bölümü: paylaşılan, takılan ve diğer filtreler, izleyiciler, kategoriler ve etiketler, seçtiğiniz sütunlar, magnet bağlantıları ve .torrent dosyaları, torrent arama, RSS akışları, paylaşım kuralları ve IP filtreleri.
    </td>
  </tr>
  <tr>
    <td width="33%" valign="top">
      <h3>🧩 Tarayıcı eklentisi</h3>
      Chrome, Edge, Brave, Opera, Vivaldi ve Firefox'taki indirmeleri devralır, videolara indirme butonu ekler ve bir sayfadaki tüm dosyaları tek tıkla toplar.
    </td>
    <td width="33%" valign="top">
      <h3>☂️ Varsayılan olarak güvenli</h3>
      SHA-256 kontrolü, SmartScreen / Gatekeeper işareti, indirilen programlar açılmadan önce soru, isteğe bağlı Multron Cloud kötü amaçlı yazılım taraması ve yalnızca imzası doğrulanınca kurulan güncellemeler.
    </td>
    <td width="33%" valign="top">
      <h3>🎨 Size göre</h3>
      Açık ve koyu tema, dokuz vurgu rengi veya kendi renginiz, Mica ve Acrylic, arka plan görselleri, yaygın tüm arşivleri otomatik açma ve 37 dil.
    </td>
  </tr>
</table>

## Hızlı başlangıç

| 1 · Kurun | 2 · Tarayıcı eklentisini ekleyin | 3 · İndirin |
| --- | --- | --- |
| [Kurulum](#kurulum) bölümünden sisteminize uygun olanı seçin: bir mağaza, bir paket yöneticisi ya da doğrudan indirme. Uygulama kendini güncel tutar. | Kurulum asistanı ilk açılışta açılır. Tarayıcınızı seçin ve eklentiyi [Chrome Web Mağazası](https://chromewebstore.google.com/detail/hgkcmkfmkomikbfpgihbmilcbmbejlme), Microsoft Edge Eklentileri *(incelemede)* ya da [Mozilla Eklentileri](https://addons.mozilla.org/firefox/addon/multron-download-manager/) üzerinden ekleyin. | Bir dosya bağlantısına tıklayın, bir videodaki **İndir** düğmesine basın ya da uygulamada herhangi bir yere bir bağlantı yapıştırın. Magnet bağlantıları ve `.torrent` dosyaları da aynı şekilde çalışır. |

## Ekran Görüntüleri

| | |
|---|---|
| <img src="docs/screenshots/downloads-dark.png" alt="Parça görünümü ile indirmeler" /> | <img src="docs/screenshots/torrent-dark.png" alt="Filtreleri, tablosu ve bir torrentin ayrıntılarıyla torrent bölümü" /> |
| **İndirmeler** — her bağlantı kendi aralığına yazar; ilerleme çubuğu baştan sona dolar ve *Parçalar* sekmesi her bağlantının aralığını canlı olarak gösterir. | **Torrentler** — paylaşılan, takılan ve hatalı torrentler için filtreler, izleyiciler, kategoriler ve etiketler, sıralanabilir sütunlar ve aktarımın tamamını gösteren Genel sekmesiyle kendi bölümü. |
| <img src="docs/screenshots/torrent-peers-light.png" alt="Açık temada bir torrentin Eşler sekmesi; TCP, uTP ve WebRTC bağlantıları" /> | <img src="docs/screenshots/torrent-settings-dark.png" alt="Bölüm anahtarları, ayrı klasörler ve otomatik torrent yönetimiyle torrent ayarları" /> |
| **Eşler** — kime, hangi istemciyle ve hangi bağlantıyla (TCP, uTP veya WebRTC) bağlı olduğunuz; eş ekleyebilir veya yasaklayabilirsiniz. | **Torrent ayarları** — İndirmeler ve Torrentler bölümlerini gösterin veya gizleyin; torrentler, `.torrent` kopyaları ve tamamlanmamış dosyalar için ayrı klasörler, içerik düzeni ve daha fazlası. |
| <img src="docs/screenshots/settings-light.png" alt="Açık temada görünüm ayarları" /> | <img src="docs/screenshots/security-dark.png" alt="Güvenlik düzeyi, SmartScreen ve daha güvenli indirme seçenekleriyle güvenlik ayarları" /> |
| **Görünüm** — açık, koyu veya sistem teması, her tema için parlaklık, vurgu renkleri ve saydamlık. | **Güvenlik** — Temel'den Katı'ya güvenlik düzeyi, SmartScreen işareti, daha güvenli indirmeler, programların güvenli açılması, eklenti onayı, TLS ve yönlendirme kuralları. |
| <img src="docs/screenshots/background-dark.png" alt="Karem Adem'in yerleşik arka planı üzerinde indirme listesi" /> | <img src="docs/screenshots/cloud-dark.png" alt="Bulut tabanlı kötü amaçlı yazılım korumasıyla Multron Cloud ayarları" /> |
| **Arka plan resmi** — kendi resminiz veya beş yerleşik arka plandan biri (Karem Adem'in Unsplash fotoğrafları) panellerin arkasından görünür. | **Multron Cloud** — antivirüsünüzden ayrı olarak tamamlanan her indirmeyi denetleyen bulut tabanlı kötü amaçlı yazılım koruması; durum çubuğu *Korunuyor* gösterir. |
| <img src="docs/screenshots/extension-youtube.png" alt="Tarayıcı eklentisinin bir YouTube videosu üzerindeki indirme düğmesi, biçim, kalite ve boyut menüsü açık" /> | <img src="docs/screenshots/extension-any-page.png" alt="Başka bir sitedeki videonun sol altına taşınmış indirme düğmesi" /> |
| **YouTube'da tek tık** — eklenti oynatıcının hemen üstüne videonun adını taşıyan bir indirme düğmesi koyar; tıklayınca biçimler (MP4, MKV, WebM…), videonun 4K'dan 144p'ye kadar bütün kaliteleri ve MP3 ya da M4A ses, her biri boyutuyla açılır. | **Her sitedeki videolar** — düğme her sayfanın en büyük videosunda çıkar; istediğiniz yere sürükleyin, o sitede orada kalır, çift tıklama yerine geri koyar. |

<div align="center">
  <img src="docs/screenshots/downloads-light.png" alt="Açık tema ile İngilizce arayüz" width="640" />
  <br>
  <sub><b>37 dil seçeneği</b> — sistem dilini otomatik takip eder (burada İngilizce gösterilmektedir).</sub>
</div>

<br>

<div align="center">
  <a href="https://www.youtube.com/watch?v=4Bk3NDFmTy4"><img src=".github/assets/DownloadManager_Preview_TR.webp" width="700" alt="Kurulum ve tanıtım videosu"></a>
  <br>
  <sub>▶ Kurulum ve tanıtım videosunu YouTube'da izlemek için görsele tıklayın.</sub>
</div>

## Kurulum

En kolay yol bir mağaza veya paket yöneticisidir: Multron Download Manager'ı tek adımda kurar ve güncel tutar. Doğrudan indirilen sürümler de kendini günceller.

### Mağazalar ve paket yöneticileri

| | Nereden | Kurulum komutu |
| :---: | --- | --- |
| <img src=".github/assets/icons/windows.svg" width="20" alt=""> | **Windows — [Microsoft Store](https://apps.microsoft.com/detail/9P9VVK151GXG)** | `winget install 9P9VVK151GXG --source msstore` |
| <img src=".github/assets/icons/windows.svg" width="20" alt=""> | **Windows — winget** | `winget install MultronCommunity.MultronDownloadManager` |
| <img src=".github/assets/icons/windows.svg" width="20" alt=""> | **Windows — [Scoop](https://github.com/Multron-Community/scoop-bucket)** | `scoop bucket add multron https://github.com/Multron-Community/scoop-bucket`<br>`scoop install multron/multron-download-manager` |
| <img src="https://cdn.simpleicons.org/chocolatey/80B5E3" width="20" alt=""> | **Windows — [Chocolatey](https://community.chocolatey.org/packages/multron-download-manager)** | `choco install multron-download-manager` |
| <img src="https://cdn.simpleicons.org/homebrew/FBB040" width="20" alt=""> | **macOS — [Homebrew](https://github.com/Multron-Community/homebrew-tap)** | `brew tap multron-community/tap`<br>`brew trust multron-community/tap`<br>`brew install --cask multron-download-manager` |
| <img src="https://cdn.simpleicons.org/snapcraft/82BEA0" width="20" alt=""> | **Linux — [Snap Store](https://snapcraft.io/multron-download-manager)** | `sudo snap install multron-download-manager` |

Microsoft Store ve Snap sürümlerinde güncellemeler uygulamanın kendisinden değil, Microsoft Store ve Snap Store'dan gelir.

### Doğrudan indirme

Sisteminiz için uygun dosyayı [en son sürümden](https://github.com/Multron-Community/Multron-Download-Manager/releases/latest) indirin. Her sürüm tüm platformları içerir.

#### <img src=".github/assets/icons/windows.svg" width="20" alt=""> Windows 10 / 11 (x64)

| Tür | Dosya | Kurulum |
| --- | --- | --- |
| Kurulum programı | `Multron-Download-Manager-<sürüm>-x64-Setup.exe` | Kurulum programını (Inno Setup) çalıştırın. Eksikse WebView2'yi kurar ve `.torrent` dosyaları ile `magnet:` bağlantılarını ilişkilendirebilir. |
| Taşınabilir | `Multron-Download-Manager-<sürüm>-x64-portable.zip` | İstediğiniz yere (USB bellek dahil) çıkarın ve `multron-download-manager.exe` dosyasını çalıştırın. Ayarlar ve indirme listesi yanındaki `data` klasöründe kalır ve yerinde güncellenir. Windows 10/11'de normalde zaten bulunan WebView2'ye ihtiyaç duyar. |

#### <img src="https://cdn.simpleicons.org/apple/A2AAAD" width="20" alt=""> macOS

| Tür | Dosya | Kurulum |
| --- | --- | --- |
| Apple Silicon (M1+) | `*_aarch64.dmg` | DMG dosyasını açın ve uygulamayı Uygulamalar (Applications) klasörüne sürükleyin. |
| Intel | `*_x64.dmg` | Yukarıdaki ile aynı. |

#### <img src="https://cdn.simpleicons.org/linux/FCC624" width="20" alt=""> Linux

| Dağıtım | Dosya | Kurulum |
| --- | --- | --- |
| Ubuntu 22.04+ / Mint 21+ / Debian 13+ (apt) | `*_amd64.deb` (veya `*_arm64.deb`) | `sudo apt install ./<dosya>.deb` |
| Debian 12 bookworm / LMDE 6 (apt) | `*_debian12_amd64.deb` (veya `*_debian12_arm64.deb`) | `sudo apt install ./<dosya>.deb` |
| Fedora 43+ (dnf) | `*_fedora_x86_64.rpm` (veya `*_fedora_aarch64.rpm`) | `sudo dnf install ./<dosya>.rpm` |
| openSUSE Leap 16 / Tumbleweed (zypper) | `*_opensuse_x86_64.rpm` (veya `*_opensuse_aarch64.rpm`) | `sudo zypper install --allow-unsigned-rpm ./<dosya>.rpm` |
| Ubuntu 22.04+ / Linux Mint 21+ / glibc 2.35+ olan her Linux | `*_amd64.AppImage` (veya `*_aarch64.AppImage`) | `chmod +x <dosya>.AppImage && ./<dosya>.AppImage` |
| Menü kaydıyla AppImage, her masaüstü (GNOME, KDE Plasma, Xfce, Cinnamon, MATE, LXQt …) | `install-appimage.py` (AppImage'ı indirir ve doğrular) | `curl -fsSL https://github.com/Multron-Community/Multron-Download-Manager/releases/latest/download/install-appimage.py \| python3 - --install-deps` |
| Snap dosyası, snapd olan her Linux | `*_amd64.snap` (veya `*_arm64.snap`) | `sudo snap install --dangerous ./<dosya>.snap`. Dosyadan kurulan snap kendini güncellemez; [Snap Store](https://snapcraft.io/multron-download-manager) sürümü güncellenir. |
| Flatpak paketi, Flatpak olan her Linux | `*-x86_64.flatpak` (veya `*-aarch64.flatpak`) | `flatpak install --user ./<dosya>.flatpak` (GNOME çalışma ortamı Flathub'dan gelir). Yeni sürüm için yeni dosyayı aynı şekilde kurun. |
| Gentoo (Portage) | [Multron overlay](https://github.com/Multron-Community/download-manager-gentoo-overlay) içindeki `net-misc/multron-download-manager-bin` | `eselect repository add multron git https://github.com/Multron-Community/download-manager-gentoo-overlay.git && emaint sync --repo multron`, `~amd64` (veya `~arm64`) anahtar kelimesini kabul edin, sonra `emerge --ask net-misc/multron-download-manager-bin` |

**Tarayıcı eklentisi:** [Chrome Web Mağazası](https://chromewebstore.google.com/detail/hgkcmkfmkomikbfpgihbmilcbmbejlme) (Chrome, Edge, Brave, Opera, Vivaldi ve diğer Chromium tarayıcılar), Microsoft Edge Eklentileri *(incelemede)* ya da Firefox için [Mozilla Eklentileri](https://addons.mozilla.org/firefox/addon/multron-download-manager/). Her sürümde elle yüklemek için `multron-browser-extension-chromium-v<sürüm>.zip` ve Firefox için imzalı `multron-browser-extension-firefox-v<sürüm>.xpi` (kalıcı kurulur) ile `-firefox-v<sürüm>.zip` de bulunur. Bkz. [Tarayıcı eklentisi](#tarayıcı-eklentisi).

<details>
<summary><b>İndirmeyi doğrulama, Linux ve macOS notları</b></summary>

Her sürüm, her dosyanın SHA-256 karmasını listeleyen imzalı bir `update.json` dosyasına sahiptir. Bu depodan `node scripts/verify-update.mjs update.json update.json.sig <dosya>` komutuyla bir indirmeyi kontrol edin veya `gh attestation verify <dosya> --repo Multron-Community/Multron-Download-Manager` komutuyla nerede derlendiğini doğrulayın (bkz. [Güncellemeler nasıl doğrulanır](#güncellemeler-nasıl-doğrulanır)).

> **Linux:** her paket amaçlandığı dağıtım üzerinde derlenir. Düz `.deb` ve AppImage Ubuntu 22.04 üzerinde derlenir, bu yüzden glibc 2.35 veya daha yenisinde çalışır: Ubuntu 22.04+, Linux Mint 21+, Debian 13+ ve 2022 sonrası çoğu dağıtım. Debian 12 (bookworm) ve LMDE 6, Debian 12 üzerinde derlenen kendi `.deb` paketine sahiptir; Fedora, Fedora 43 üzerinde derlenen kendi `.rpm` paketine sahiptir ve openSUSE, Leap 16 üzerinde derlenen kendi `.rpm` paketine sahiptir (Tumbleweed üzerinde de çalışır). Otomatik güncellemeler her kurulumu kendi dağıtımı için derlenen pakette tutar. Ubuntu 22.04 ve Linux Mint 21'den eski sürümler desteklenmez.

> **macOS:** derlemeler henüz Apple noter onayından (notarization) geçmemiştir. İlk seferinde uygulamayı bir kez açın, ardından **Sistem Ayarları → Gizlilik ve Güvenlik** bölümünde **Yine de Aç**’a tıklayın. macOS uygulamanın hasarlı olduğunu söylerse Terminal’de `xattr -cr "/Applications/Multron Download Manager.app"` komutunu çalıştırın. Multron Download Manager ile indirilen kopyalar (ve güncellemeleri) bu adım olmadan açılır.

</details>

<details>
<summary><b>Yardımcı araçlar: yt-dlp, FFmpeg ve Deno</b></summary>

Elle hiçbir şeyin kurulması gerekmez:
- **yt-dlp**, ilk kullanımda uygulamanın veri klasörüne en son GitHub sürümünden indirilir (Python gerekmez).
- **FFmpeg** (çoğu site, YouTube dahil, video ve sesi ayrı akışlar olarak sunduğundan ve MP3 dönüştürme için gereklidir) Windows, macOS ve Linux'ta (x86_64 ve arm64, ayrıca AppImage'dan) ilk medya indirmesinde veya *Ayarlar → Medya* bölümünden otomatik olarak kurulur. Sistemde zaten kurulu olan bir FFmpeg varsa o kullanılır.
- **Deno** (yt-dlp'nin YouTube'un hız kontrolünü yanıtlamak için ihtiyaç duyduğu JavaScript çalışma zamanı; o olmadan YouTube indirmeleri yaklaşık 100 KB/s'ye yavaşlatır) Windows (x86_64), macOS ve Linux (x86_64 ve ARM64) üzerinde bir YouTube videosunu ilk indirdiğinizde otomatik olarak kurulur. Sisteminizde zaten var olan bir Deno kullanılır. yt-dlp ve FFmpeg ile güncel tutulur.
- **Her zaman güncel** — *Ayarlar → Güncellemeler ve Hakkında* içinden kapatmadığınız sürece Multron Download Manager başladığında ve her 6 saatte bir yt-dlp'yi, Deno'yu ve kurduğu FFmpeg'i kontrol eder ve video indirilmiyorken bunları günceller (aksi takdirde 30 dakika sonra tekrar dener). Yeni FFmpeg eskisinin yanına çıkarılır ve yalnızca tamamlandığında değiştirilir. Windows ve Linux'ta FFmpeg en fazla haftada bir kez yenilenir, çünkü derlemeleri günlük olarak değişir; macOS'ta yeni bir sürüm çıktığında yenilenir. Sistem paket yöneticisinden gelen bir FFmpeg paket yöneticisine bırakılır.
- Dosyalarınızla aynı çoklu bağlantı motoruyla indirilirler. FFmpeg kurulurken indirme kendi durumunu gösterir (`FFmpeg: 61 MB / 142 MB · FFmpeg Kuruluyor · %43`, ardından *FFmpeg Çıkarılıyor*); duraklatma veya kaldırma kurulumu durdurur. Kurulum başarısız olursa bir uyarı nedenini belirtir ve video daha düşük bir kalitede kaydedilir.

</details>

## Özellikler

<details open>
<summary><b>⚡ Hız</b></summary>

- **Çoklu bağlantılı indirme** — her dosya paralel bayt aralıklarına bölünür; **varsayılan olarak 8 bağlantı** kullanılır, indirme çalışırken bile genel veya indirme bazında 1'den 100'e kadar ayarlanabilir.
- **Hıza göre iş çalma (Work stealing)** — bir bağlantı kendi aralığını bitirdiğinde, tamamlanması en uzun sürecek aralığın bir kısmını devralır. Bölünme her bağlantının ölçülen hızına göre yapılır: yavaş bir bağlantı yalnızca yaklaşık bir saniyede bitirebileceği kadarını tutar, hızlı olan ise geri kalanını alır. Böylece son bayta kadar tüm bağlantılar meşgul kalır ve yavaş sunucular indirmeyi geciktirmez.
- **Sunucunun ülkesi ve ping'i** — her etkin indirme, sunucusunun ülkesini ve ona kaç milisaniyede ulaşıldığını gösterir; ayrıntılarda adresi de yazar, torrentlerde aynısı her tracker için görünür. Ülke, [DB-IP.com](https://db-ip.com) listesinden (yaklaşık 4 MB, ayda bir) kendi bilgisayarınızda bulunur, yani adresler hiçbir yere gönderilmez. Proxy veya Tor üzerinden kullanılmaz ve *Ayarlar › Bağlantı* bölümünden kapatılabilir.
- **Duran bağlantılar yenilenir** — diğerleri indirmeye devam ederken 3 saniye boyunca hiçbir şey almayan bir bağlantı, 30 saniyelik zaman aşımını beklemek yerine kaldığı yerden tekrar açılır.
- **Doğrudan diske yazma** — dosya önceden tahsis edilir (NTFS'de sparse/seyrek olarak oluşturulur, böylece sıfırla doldurma gecikmeleri yaşanmaz; Linux ve macOS'ta `fallocate` / `F_PREALLOCATE` ile gerçek alan ayrılır) ve her bağlantı doğrudan nihai konumuna yazar. Birleştirme adımı yoktur: son bayt diske indiğinde dosya hazırdır.
- **Disk alanı kontrolü** — sürücüye sığmayan bir indirme, sona yakın başarısız olmak yerine net bir mesajla başlamadan önce durur.
- **Güvenli devam etme** — sunucunun ETag / Last-Modified bilgisi saklanır ve her aralık isteğinde `If-Range` ile gönderilir. Dosya sunucuda değiştiyse, Multron Download Manager iki sürümü karıştırmak yerine baştan başlar; her aralık yanıtı ayrıca istenen konum ve toplam boyuta göre kontrol edilir.
- **Aralık başına tek TCP bağlantısı** — indirmeler için HTTP/1.1 zorunlu kılınır, böylece aralıklar tek bir HTTP/2 soketine sıkıştırılmaz.
- Duraklatma, çökme veya yeniden başlatma sonrasında devam edebilme; kademeli bekleme süresiyle otomatik yeniden denemeler; indirme bazlı ve genel hız sınırları (varsayılan olarak sınırsız).
- **Kararsız hatlar** — ilerleme kaydettikten sonra kopan bir bağlantı başarısız deneme sayısını sıfırlar; böylece sürekli kopan bir hatta indirme bağlantılarını tek tek kaybetmek yerine tam hızla sürer (her bağlantının 300 KB'tan sonra koptuğu testte 14,5 yerine 5,7 saniye). Dolan bir disk, indirmeyi tekrar tekrar denemek yerine açık bir mesajla hemen durdurur.
- **Ağ değişikliklerine dayanıklı** — bağlantı koptuğunda (VPN veya GoodbyeDPI açılıp kapatıldığında, Wi-Fi değiştirildiğinde), indirme *Ağ bekleniyor* durumuna geçer, siteye tekrar erişilene kadar bekler ve taze bağlantılarla devam eder (*Yeniden bağlanılıyor*). Parçaları bozuk gelen video akışları FFmpeg hatasıyla başarısız olmak yerine atılır ve tekrar çekilir.
- **İşe yaradıkça daha fazla bağlantı** — büyük dosyalar (32 MB ve üstü, değiştirilebilir) 16 bağlantıyla, küçükler sizin bağlantı sayınızla başlar ve indirme, her adım onu belirgin şekilde hızlandırdığı sürece bağlantı ekler: önce ikiye katlar, sonra her seferinde yarısı kadar, 64'e kadar. İşe yaramayan bir adımda geri döner ve orada kalır. Her bağlantının hızını sınırlayan siteler bu sayede çok daha hızlı iner ([hız testinde](#hız-testi) 200 MB 11 yerine 5,6 saniyede). *Ayarlar → Bağlantı → Bağlantıları otomatik olarak artır* ve *Büyük dosyaları 16 bağlantıyla başlat*, ikisi de varsayılan olarak açık.
- **Yavaş bağlantılar yeniden kurulur** — diğer bağlantıların tipik hızının üçte birinin altında kalan bir bağlantı kapatılıp yeniden açılır, çoğu zaman sitenin daha hızlı bir sunucusuna, ve kaldığı yerden devam eder.
- **Sitenin tüm sunucuları** — bir site birden fazla sunucudan yanıt verdiğinde, indirmenin bağlantıları hepsinin ilkine gitmek yerine tümüne dağıtılır.
- **Yoğun sunuculara nazik** — bir site bir bağlantıya "çok fazla istek" veya "meşgul" yanıtı verdiğinde o bağlantı durur ve indirme tekrar tekrar kapıyı çalmak yerine daha az bağlantıyla devam eder ([hız testine](#hız-testi) bakın).
- **Küçük dosyalar beklemez** — 10 MB'tan küçük dosyalar büyük indirmelerin arkasında beklemek yerine kuyruğun yanında hemen başlar, aynı anda en fazla 4 tane daha.
- **Sunucu istisnaları** — tek tek sunuculara kendi bağlantı sayıları verilebilir; örneğin daha fazlasını engelleyen bir site için 1, kendi sunucunuz için 32.
- **Proxy ve DNS** — sistemin proxy ayarları, proxy yok ya da sitelerin gördüğü adresi ve ülkeyi gösteren *Test* düğmesiyle kendi HTTP, HTTPS, SOCKS4 veya SOCKS5 proxy'niz; sistemin DNS'i, bilinen bir DNS (Cloudflare, Google, Quad9, AdGuard…) ya da kendi sunucularınız, en hızlısını seçen hız testiyle. *Ayarlar → Proxy ve DNS*.
- **İndirmeler yalnızca VPN'den** — doğrudan ve video indirmeleri tek bir ağ bağdaştırıcısına, örneğin VPN'inize bağlanabilir. Bağlı değilken başka bir yoldan çıkmak yerine beklerler (*Ağ bağdaştırıcısı bekleniyor*) ve o geri gelince kendiliğinden devam ederler. Kendi DNS sunucularınıza giden sorgular da aynı bağdaştırıcıyı kullanır. *Ayarlar → Proxy ve DNS → Ağ bağdaştırıcısı*.

</details>

<details>
<summary><b>➕ İndirme ekleme (JDownloader tarzı)</b></summary>

- **Bağlantı yakalayıcı** — *Ayarlar → Dosyalar → Bağlantı yakalayıcı* açıldığında kopyaladığınız her bağlantı (http, https ve magnet, aynı anda birden çok da olabilir) toplanır; pencerenin altındaki çubuk bunları, indireceklerinizi seçtiğiniz bir listede açar. Listede zaten olan bağlantılar atlanır. Varsayılan olarak kapalıdır.
- **Birden çok bağlantıyı aynı anda ekleme** — yeni indirme penceresindeki *Birden çok bağlantıyı aynı anda ekle…* her satıra bir bağlantı alır; `dosya[01-20].zip` gibi bir sayı aralığı her numarayı ekler (baştaki sıfırlar korunur, en fazla 1.000 bağlantı).
- **Seçimlerinizi hatırlar** — *Kayıt yeri* alanının altındaki *Sonraki indirmeler için bu klasörü hatırla*, seçtiğiniz klasörü tiki kaldırana kadar saklar; *Bitince* sekmesi dosyayı açma, klasörünü açma ve pencereyi kapatma seçimlerini sonraki indirmeler için tutabilir, videolarda seçtiğiniz kalite ve biçim de saklanabilir. *Ayarlar → Tarayıcı Entegrasyonu → İndirme penceresi* neyin hatırlandığını *Unut* düğmesiyle gösterir.
- **Arşivin içinden tek tek dosya** — kısmi indirmeye izin veren bir sunucudaki ZIP (ayrıca `.jar`, `.apk`, `.docx`, `.epub` ve ZIP tabanlı diğer dosyalar), ISO 9660 veya UDF disk görüntüsü, TAR, 7z ya da RAR için yeni indirme penceresindeki *Arşivin içine göz at*, yalnızca arşivin dizinini okuyarak içindeki dosyaları listeler (klasörler, boyutlar, tarihler, arama, onay kutuları). İşaretlediğiniz her dosya kendi indirmesi olur; çok bağlantılı motorla yalnızca o dosyanın baytlarını indirir ve açar (Deflate, Deflate64, LZMA/LZMA2, PPMd), isterseniz klasörleriyle birlikte. Tek başına çıkarılamayan dosyalar — şifreli olanlar, sıkıştırılmış RAR, katı bir 7z bloğundaki dosyalar (gerektirdikleri blok boyutuyla gösterilir) veya `.tar.gz` gibi tek akış hâlinde sıkıştırılmış arşivler — işaretlenir ve arşivin tamamı her zamanki gibi indirilebilir.
- **Beklemenizi isteyen siteler** — HTTP 429 veya 503 yanıtında indirme, sitenin istediği kadar (`Retry-After`, en fazla 15 dakika) geri sayımla bekler ve sonra kendiliğinden devam eder.
- **Süresi dolan bağlantılar yenilenir** — bir bağlantı HTTP 403 veya 410 ile sona erdiğinde indirme siteden yeni bir bağlantı ister (*Bağlantı yenileniyor*) ve kaldığı yerden devam eder. Site yeni bağlantı vermezse bir pencere açılır: yeni bağlantıyı oraya yapıştırabilir veya indirmeyi web sayfasından yeniden başlatabilirsiniz, uygulama bağlantıyı tarayıcınızdan alır.
- **Her indirmeden önce sorma** — *Ayarlar → Tarayıcı Entegrasyonu → Her indirmeden önce sor*, tarayıcıdan gelen her indirme için ana pencereden ayrı küçük bir pencere açar. Klasörü, dosya adını, kaliteyi ya da SHA-256 değerini orada değiştirirsiniz; indirme sonra o pencerede sürer ve ana listede de görünür: canlı hız grafiği, kalan süre, ortalama ve en yüksek hız, bölünmüş indirmenin parçaları ve indirme sürerken değiştirebileceğiniz bağlantı sayısı.
- **Küçük dosyaları yok say** — *Ayarlar → Tarayıcı Entegrasyonu → Şundan küçük dosyaları yok say (KB)* küçük dosyaları tarayıcıya bırakır; bu hem tarayıcının başlattığı indirmeler hem de tıkladığınız dosya bağlantıları için geçerlidir. 1024 KB, 1 MB eder; 0 her dosyayı alır. Aynı ayar eklentinin açılır penceresinde *Gelişmiş* altında da var; ikisinden büyük olan geçerlidir. Torrentler, videolar ve kendiniz gönderdiğiniz bağlantılar her zaman alınır.

</details>

<details>
<summary><b>⏯️ Kuyruk ve hız kontrolü</b></summary>

- **Sıralı mod** — araç çubuğundaki **Paralel / Teker teker** butonuna tek bir tıklama, dosyaların yan yana yerine sırayla indirilmesini sağlar.
- **Kuyruğu yeniden sıralama** — kuyruktaki her indirme kendi sırasını gösterir (`#1`, `#2`…); ↑ / ↓ butonları indirmeyi taşır (çift tıklama: en üste / en alta).
- **Sıralama, gruplama ve öncelik** — *Sırala ve grupla* listeyi tarihe, ada, boyuta, ilerlemeye, duruma veya siteye göre sıralar; duruma, tarihe, siteye veya kategoriye göre gruplar. Bekleyen bir indirmenin önceliği yüksek, normal veya düşük olabilir, *Şimdi başlat* kuyruğu atlar, *Belirli bir saatte başlat…* tek bir indirmeye kendi başlama saatini verir. Sağ tık menüsü ayrıca bir siteden gelen ya da aynı durumdaki her şeyi seçer, başarısız olanların hepsini yeniden dener.
- **Haftalık plan** — *Ayarlar → Zamanlayıcı* haftanın her saatini boyamanızı sağlar: tam hız, yavaş ya da indirmeler beklesin. Hazır planlar vardır, sayfa sıradaki değişikliği gösterir, zamanlayıcı bir süre dinlendirilebilir ve bilgisayar uyurken kaçırılan başlangıç telafi edilir.
- **Siz yokken tam hız** — bir süre (varsayılan 5 dakika) klavye veya fare kullanılmadığında genel ve alternatif indirme sınırları kaldırılır, siz döner dönmez geri gelir; bu sırada durum çubuğunda *Tam hız* görünür. Varsayılan olarak kapalı: *Ayarlar → Aktarım*.
- **Pildeyken indirmeleri duraklat** — dizüstü bilgisayarın fişi çekildiğinde çalışan ve sıradaki indirmeler duraklar, yeniden takıldığında kendiliğinden devam eder. Varsayılan olarak kapalı: *Ayarlar → Aktarım*.
- **İndirme başına hız sınırı** — indirme üzerindeki gösterge butonu Sınırsız, 256 KB/s, 512 KB/s, 1, 2, 5 veya 10 MB/s seçenekleri sunar, böylece bant genişliğinizi indirmeler arasında bölebilirsiniz. Sınırlandırılmış bir indirme `≤ 1 MB/s` rozeti gösterir.

</details>

<details>
<summary><b>🗂️ Listeyi yönetme</b></summary>

- **Yanlışlıkla yinelenen indirme yok** — listede zaten bulunan bir bağlantıyı veya torrenti eklemek, öncelikle tekrar indirilip indirilmeyeceğini soran bir sistem uyarısı açar ve ona gitmek için *Mevcut olanı göster* seçeneği sunar.
- **Web sayfası gibi yakınlaştırma** — Ctrl ve fare tekerleği (macOS'ta ⌘) ya da Ctrl + ve Ctrl − arayüzü %50 ile %200 arasında büyütür veya küçültür; Ctrl 0 %100'e döndürür. Seçilen boyut saklanır.
- **Birden fazla indirme seçme** — Ctrl+tıklama (macOS'ta ⌘+tıklama) tekil indirmeleri seçer, Shift+tıklama bir aralığı seçer ve Ctrl+A geçerli görünümdeki her şeyi seçer. Listenin üzerindeki çubuk hepsi için *Duraklat*, *Devam Et* ve *Kaldır* seçenekleri sunar; **Delete** seçimi kaldırır ve **Esc** seçimi temizler.
- **Değiştirebileceğiniz klavye kısayolları** — 30 işlemin tuşu vardır ya da olabilir: ekleme, duraklatma, sürdürme, arama, her sayfayı açma ve seçili indirmeleri duraklatma, açma, yeniden adlandırma, taşıma, kaldırma ya da sıralama. **F1** listeyi açar; oradaki bir kısayola tıklayıp istediğiniz tuşlara basın. Pencereler yalnızca Tab, Enter ve Esc ile de kullanılabilir, **Ctrl+K** ise her komutu ve ayarı bulur.
- **Kendi dilinizde kategori klasörleri ve kendi kategorileriniz** — *Kategori klasörlerine ayır* klasörleri uygulama dilinde adlandırır (örneğin Rusçada *Видео*) ve dili değiştirdiğinizde klasörlerin yeniden adlandırılıp adlandırılmayacağını sorar; içlerindeki indirmeler de taşınır. Her kategorinin kendi klasörü olabilir; kendi kategorileriniz (örneğin `epub mobi` için *E-kitaplar*) de kendi klasörlerini alır.
- **Sadece kullandıklarınızı gösteren kenar çubuğu** — ögeleri gruplar arasında sürükleyin, kendi gruplarınızı oluşturun ve alttaki göz butonuyla bütün grupları (Kaynaklar, Kategoriler, Araçlar, Etiketler), içlerindeki tek tek ögeleri veya üstteki durum girişlerini gizleyin. Düzenlerken gizlenenler soluk görünür, böylece tekrar gösterebilirsiniz; *Tüm İndirmeler* her zaman kalır. Bir ögeye, gruba veya durum girişine sağ tıklamak; açma, yukarı-aşağı ya da başka gruba taşıma, kategoriyi düzenleme, grubu daraltma veya sıralama, kategori ya da grup ekleme ve kenar çubuğundan kaldırma seçenekleri olan bir menü açar; bu menü *Ayarlar → Görünüm* içinden kapatılabilir.
- **Dosyaları varsayılan olarak silme** — bir seçenek, kaldırma penceresindeki *İndirilen dosyaları da sil* kutusunu varsayılan olarak işaretler.
- **Listeyi temizleme** — araç çubuğundaki ✓ butonu *Bitenleri temizle*, *Başarısız olanları temizle* ve *Tümünü temizle…* seçeneklerini açar. Birden fazla indirmeyi kaldırmak bir kez onay ister ve indirilen dosyaları da silebilir.
- **Diskten silme kapsamlıdır** — tamamlanmamış medya indirmeleri yt-dlp'nin geçici parçalarını da (`.part`, fragmentler, ayrı video ve ses akışları) kaybeder ve başka bir programda hala açık olan veya taranan bir dosya birkaç saniye boyunca silinmek üzere yeniden denenir. Hala silinemiyorsa Multron Download Manager hangi dosyanın kaldığını bildirir.

- **İndirmeye özel kategori** — indirmeleri (her durumda, birden çok seçili olanlar da) kenar çubuğundaki bir kategorinin üzerine sürükleyin ya da *Etiketler ve notlar* sekmesini veya *Kategori…*'yi kullanın; bir indirme, dosya türünden bağımsız olarak herhangi bir kategoride (yerleşik ya da kendi kategorileriniz) gösterilebilir. Siz başka birini veya *Otomatiğe döndür*'ü seçene kadar orada kalır; dosyanın kendisi taşınmaz.
</details>

<details>
<summary><b>📦 Arşivler ve dosya silme</b></summary>

- **Otomatik çıkarma** — biten arşivler 7-Zip veya WinRAR olmadan Multron Download Manager tarafından açılır: ZIP, 7z, RAR/RAR5, tar ve sıkıştırılmış dosyalar (`.gz`, `.tgz`, `.bz2`, `.xz`, `.zst`, `.lz`), bölünmüş arşivler (`ad.part1.rar`, `ad.7z.001`, `ad.zip.001`) ve 50 GB'tan büyük arşivler. İlerleme çubuğu yüzdeyi, boyutu, dosya sayısını, hızı, kalan süreyi ve açılan dosyayı gösterir; önce boş disk alanı denetlenir, kayıtlı arşiv parolaları sırayla denenir ve arşiv bombaları durdurulur.
- **Parola korumalı arşivler** — bir ZIP veya 7z arşivi kilitli olduğunda, Multron Download Manager parolasını sorar, özel bir klasörde açar ve içindeki dosyaları tarar.
- **Kurtarılamayacak şekilde parçalama** — kaldırma penceresi indirilen dosyaları silmeden önce rastgele verilerle üzerine yazabilir, adlarını ve gizli veri akışlarını da temizler (*Otomatik* SSD'lerde 1, sabit disklerde 3 geçiş kullanır; 1, 3 veya 7 geçiş seçilebilir). Bir arşivin çıkarıldıktan sonra ne olacağı — saklamak, Geri Dönüşüm Kutusu, silmek veya parçalamak — *Ayarlar → Dosyalar → Arşivler*'de seçilir.

</details>

<details>
<summary><b>🎬 Videolar, torrentler ve dosya barındırma siteleri</b></summary>

- Kuyruklama özellikli doğrudan HTTP/HTTPS indirmeleri (eşzamanlı indirme sayısı yapılandırılabilir).
- **yt-dlp** aracılığıyla medya indirmeleri — YouTube (Shorts ve oynatma listeleri dahil), Reddit, Instagram, X/Twitter, TikTok, Facebook, Vimeo, Twitch, SoundCloud ve çok daha fazlası. 12K'ya kadar her kalite ya da yalnızca ses (MP3, M4A, FLAC ve daha fazlası).
  - YouTube, YouTube kopyalanan oturum çerezlerini reddettiği için ("Sayfanın yeniden yüklenmesi gerekiyor") önce **tarayıcı çerezleriniz olmadan** indirilir. Çerezler yalnızca YouTube oturum açılmasını istediğinde kullanılır (yaş kısıtlamalı, gizli veya yalnızca üyelere özel videolar). Diğer siteler önce çerezleri kullanır ve site bunları reddederse çerezsiz tekrar dener.
  - Sayfada yalnızca "YouTube" yazsa bile gerçek video başlığı hemen gösterilir.
  - **MP4 her yerde çalışır** — MP4 kapsayıcısı ile *En iyi kalite*, her oynatıcının ve Windows Film ve TV'nin gösterebildiği H.264 video ve AAC sesi (YouTube'da genellikle 1080p'ye kadar) seçer. YouTube, 1440p ve 4K'yı yalnızca VP9/AV1 olarak sunar; bunları elde etmek için bu çözünürlükleri *MP4 (H.264, her yerde açılır)* biçiminde de açıkça seçin (VP9/AV1 destekli bir oynatıcıya veya MKV'ye ihtiyaç duyarlar).
  - **12K'ya kadar her kalite** — *En İyi*, bir videonun sahip olduğu en yüksek çözünürlüğü (4K, 8K, 12K) alır; ayrıca uygulama içinde ve tarayıcı eklentisinde 12K, 8K, 5K, 4K, 1440p, 1080p, 720p, 480p, 360p, 240p, 144p veya yalnızca ses (MP3, M4A, AAC, Opus, OGG Vorbis, FLAC, WAV, ALAC) seçebilirsiniz. Her kalite indirmeden önce boyutunu gösterir. Videolar MP4, MP4 (H.264, her yerde çalışır — WhatsApp, telefonlar ve TV'ler için), MKV, WebM, MOV, AVI veya FLV olarak kaydedilebilir, yeni indirme penceresinde veya eklenti menüsünde indirme başına seçilebilir.
  - **Çoklu bağlantılı video indirmeleri** — yt-dlp videoyu bulur ve tek bir dosya olarak sunulan bir video, çoklu bağlantı motoruyla indirilir (indirmenin *Bağlantılar* ayarı kullanılarak), ardından resim ve sesi birleştiren, meta verileri ve küçük resmi ekleyen yt-dlp'ye geri teslim edilir. YouTube videoları da YouTube'un yavaşlatmaması için en fazla 8 MB'lık isteklerle motor üzerinden geçer. Parçalar halinde sunulan videolar (HLS / DASH), *Bağlantılar* ayarının izin verdiği kadar çok parça aynı anda çekilecek şekilde (100'e kadar) alınır. Bir video indirilirken bağlantıları değiştirmek, ilerlemeyi kaybetmeden iki saniye içinde uygulanır. Doğrudan yöntem bir video için çalışmazsa, yt-dlp videoyu kendi başına indirir.
- **Google Drive** (büyük dosya onayı ve Docs/Sheets/Slides dışa aktarma dahil), **MEGA** (AES-128-CTR ile anında şifresi çözülür), **Dropbox**, **MediaFire**, **Pixeldrain** ve **GitHub** için paylaşım bağlantısı çözücüler.
- **Torrent arama** — Torrents-CSV, Internet Archive, RuTor, RuTracker ve NNM-Club (son ikisi tarayıcı oturumunuzla) ve eklediğiniz sitelerde (`{query}` içeren herhangi bir RSS, Atom veya Torznab arama adresi, örneğin Jackett veya Prowlarr) aynı anda arar; seeder, leecher, boyut ve tarihi gösterir.
- Yerleşik **BitTorrent istemcisi** (librqbit): magnet bağlantıları, .torrent dosyaları, dosya seçimi, DHT, uTP, UPnP, LSD, izleyiciler, besleme (seeding) kuralları, dosya öncelikleri, WebTorrent, I2P, IP filtreleri, SOCKS5 vekil sunucusu ve BiglyBT tarzı ayrıntı görünümü (Hız, Dosyalar, Seçenekler, Kaynaklar, Eşler, Parçalar, Bilgi, Gizlilik, Günlük).
- **SHA-256 doğrulaması** — isteğe bağlı olarak her dosyanın beklenen karmasını (hash) sorar ve indirme bittiğinde otomatik olarak doğrular.

</details>

<details>
<summary><b>🎨 Görünüm</b></summary>

- **Açık ve koyu temalar** veya **Sistem temasına uy** (Windows, macOS ve Linux'u takip eder ve onlarla birlikte geçiş yapar). Araç çubuğundaki güneş/ay butonu manuel olarak geçiş sağlar.
- **Dokuz vurgu rengi ve kendi renginiz** — Mavi (varsayılan), Camgöbeği, Yeşil, Turuncu, Mor, Kırmızı, Pembe, Camgöbeği Yeşili ve Gri ya da *Özel renk* ile istediğiniz herhangi bir renk — butonlar, ilerleme çubukları ve saydam arka planların tonu için kullanılır.
- **Cam efekti** (varsayılan olarak açık) — kartlar, butonlar ve alanlar Multron Win Cleaner'daki gibi yumuşak bir parlaklık ve açık renkli bir üst kenar kazanır.
- Üç yoğunlukta (Hafif, Orta, Güçlü) **Saydamlık efektleri**: Windows 11'de **Acrylic** veya **Mica**, Windows 10'da Bulanıklık, macOS'ta canlanma (vibrancy). Linux düz arka planları korur; tema ve renkler yine de geçerlidir.
- **Parlaklık** — açık tema ve koyu tema için ayrı birer kaydırıcı arka planları koyulaştırır veya açar, örneğin açık tema ekranınız için fazla parlaksa; yazıların okunurluğu korunur.
- **Arka plan resmi** — pencerenin arkasında kendi resminiz veya beş yerleşik arka plandan biri (Karem Adem'in [Unsplash](https://unsplash.com/license) fotoğrafları); panel saydamlığı ayarlanabilir, bulanıklık kapatılabilir veya 1–30 px arasında ayarlanabilir.

</details>

<details>
<summary><b>☂️ Güvenlik</b></summary>

- **Güvenlik düzeyi** — *Ayarlar → Güvenlik*'in başında Windows'taki Kullanıcı Hesabı Denetimi gibi bir kaydırıcı: Temel, Standart (varsayılan), Yüksek veya Katı; bunlar tüm güvenlik seçeneklerini, diğer bölümlerdeki korumalarla birlikte (uygulama ve yt-dlp güncellemeleri, indirme sayfasındaki sağlama toplamı kontrolü, Multron Cloud tehdit engelleme, karantina ve yeniden kontrol; Standart’tan itibaren tarayıcı indirmelerinden önce sorma, Yüksek’ten itibaren uygulama kapanınca kayıtlı tarayıcı çerezlerini silme, Katı’da arşivleri kendiliğinden açmama) tek seferde ayarlar, birini kendiniz değiştirirseniz *Özel* görünür. Yüksek ayrıca `http://` bağlantılarından gelen programları ve tarayıcının gönderdiği yerel ağ bağlantılarını reddeder, Katı ise ek olarak her `http://` bağlantısını reddeder ve indirilen her dosya açılmadan önce sorar.
- **Uygulama kilidi, engellenen dosya türleri ve siteler** — uygulama açılırken, birkaç dakika kullanılmayınca veya pencere gizlenince parola istenebilir; indirmeler bu sırada sürer. Kilit başkalarını pencereden uzak tutar, dosyaları şifrelemez. Engellediğiniz dosya uzantıları ve siteler hiç indirilmez ya da yalnızca listenizdeki sitelere izin verirsiniz.
- **Gizlilik düzeyi** — *Ayarlar → Gizlilik*'te Normal, Daha gizli ve En gizli düzeyleri ile her seçenek ayrı ayrı bulunur: bağlantılardan izleme kodlarının silinmesi, sayfa adresi olarak yalnızca sitenin adı, dosyalara web adresinin yazılmaması, üzerine gelene kadar bulanık adlar, geçmişin birkaç gün sonra unutulması ve *İzleri şimdi sil*. Sayfa, uygulamanın kendiliğinden nerelere bağlandığını da listeler.
- **SmartScreen / Gatekeeper** — tamamlanan dosyalar "internet üzerinden indirildi" işaretini alır, böylece sistem açıldıklarında bunları kontrol eder ve indirme bir **SmartScreen** (veya **Gatekeeper**) rozeti gösterir; antivirüsünüz bir indirmeyi engellediğinde veya kaldırdığında bir uyarı ile işaretlenir. Bkz. [Güvenlik ve gizlilik](#güvenlik-ve-gizlilik).
- **Multron Cloud ile bulut tabanlı kötü amaçlı yazılım koruması (test aşamasında)** — tamamlanan her indirme, antivirüsünüzden ayrı olarak bulutta kontrol eden ve kendine ait bir **Multron Cloud** rozeti bulunan bir **Kötü amaçlı yazılım tara** butonuna sahiptir. Tamamlanan programların ve betiklerin, biten torrentlerin her dosyasının ve arşivlerin içindeki dosyaların otomatik taranması varsayılan olarak açıktır; sözleşme Multron Download Manager başladığında bir kez sorulur ve reddetmek otomatik taramayı kapatır. Hangi dosya türlerini kontrol edeceğini siz seçersiniz (varsayılan olarak programlar ve betikler veya tüm dosyalar).
- **Tarama sonuçlarını temizleme** — her indirme kendi Multron Cloud sonucunu (örneğin *Multron Cloud: taranmadı*) ve antivirüsünüz durdurduğunda *Antivirüsünüz tarafından engellendi* bilgisini gösterir; bir dosyanın neden taranmadığını veya ne bulunduğunu görmek için bir rozete tıklayın.
- **İndirme ve tarama bildirimleri** — bir indirme başladığında, bittiğinde (*Aç* ve *Klasörde göster* ile) veya başarısız olduğunda, bir indirmenin Multron Cloud taraması bittiğinde ve antivirüsünüz bir indirmeyi engellediğinde, Multron Download Manager'ın kendi kartları ekranın köşesinde, diğer pencerelerin üzerinde ve uygulama arka plandayken veya simge durumundayken açılır. Windows, macOS veya Linux bildirim ayarlarına bağlı değildirler. Her iki tür de *Ayarlar → Başlangıç ve Kapatma* bölümünden kapatılabilir; *Bildirimleri pencere içinde de göster* seçeneği, ön plandayken bunları pencere içinde gösterir.
- **Yanlışlıkla program çalıştırma yok** — indirilen bir programa çift tıklamak veya aç butonuna basmak, bu seçeneği kapatmadığınız sürece, çalıştırmadan önce dosyayı, nereden geldiğini, Multron Cloud sonucunu ve SmartScreen'in kontrol edip etmeyeceğini göstererek ve henüz taranmamış dosyalar için *Önce tara* seçeneğiyle onay ister. İndirme penceresinden veya bir bildirimden açtığınızda indirme penceresi kapanır ve soru, ana pencereyi öne getirmeden kendi küçük penceresinde çıkar.

</details>

<details>
<summary><b>🖥️ Masaüstü entegrasyonu</b></summary>

- Sistem tepsisi (sistem çekmecesi) simgesiyle **arka planda** çalışır; pencereyi kapatmak indirmeleri, beslemeyi (seeding) ve tarayıcı köprüsünü canlı tutar.
- **Taşınabilir (Portable) Windows sürümü** — taşınabilir zip dosyasını herhangi bir yere (USB bellek dahil) çıkarın; ayarlar ve indirme listesi `data` klasöründe kalır ve kendi kendini bulunduğu yerde günceller.
- **Sistemle birlikte başlat** — tepside gizli olarak başlayacak şekilde *Windows ile başlat*, macOS'ta *Oturum açıldığında aç* (Giriş Öğeleri) veya Linux'ta (GNOME, KDE, Xfce…) bir otomatik başlatma girdisi.
- **Görev çubuğunda ilerleme** — dosyalar indirilirken, Windows görev çubuğundaki Multron Download Manager butonu (macOS'taki Dock simgesi) genel ilerleme ile dolar ve sağ alt köşesinde (vurgu renginizde) dönen bir halka alır; tepsi simgesi aynı halkayı alır ve ipucu yüzdeyi ve hızı gösterir. Multron Download Manager arka plandayken bir indirme bittiğinde, başarısız olduğunda veya bir tehdit bulunduğunda görev çubuğu butonu yanıp söner.
- Bildirimler, .torrent dosyalarını sürükleyip bırakma, eklemek için herhangi bir yere bağlantı yapıştırma.
- **Telefondan uzaktan kontrol** — telefondan veya başka bir bilgisayardan tarayıcıyla ilerlemeyi ve hızı görün, duraklatın, sürdürün, bağlantı ekleyin ve hız sınırı koyun. *Ayarlar → Uzaktan kontrol* her adres için bir QR kodu gösterir: açmak için telefon kamerasıyla tarayın. Parolayla korunur, 5 yanlış denemeden sonra 10 dakika kilitlenir ve yerel ağa izin vermediğiniz sürece yalnızca bu bilgisayardan erişilebilir. Varsayılan olarak kapalı.
- **Komut satırından bağlantılar** — `multron-download-manager https://example.com/file.zip` (magnet bağlantısı veya `.torrent` dosyası da olur) yeni indirme penceresini açar; uygulama zaten açıksa onda.
- **Zorunlu güncellemeler** — Multron Download Manager başladığında GitHub Releases'i kontrol eder; yeni bir sürüm varsa indirme ilerlemesiyle birlikte *Multron Download Manager x.y.z sürümüne güncelleniyor* gösterir, sürümün imzalı `update.json` dosyasını ve dosyanın SHA-256 karmasını kontrol eder (bkz. [Güncellemeler nasıl doğrulanır](#güncellemeler-nasıl-doğrulanır)), uygulama kullanılmadan önce kurar ve yeniden başlatır. *Sonra* düğmesi önce uygulamayı açar ve güncellemeyi bir sonraki açılışta kurar; yarıda kalan indirme kaldığı yerden sürer. İnternet bağlantısı olmadığında Multron Download Manager normal şekilde başlar ve bir sonraki sefer tekrar dener; indirme üç kez başarısız olursa devam etmenize izin verir ve bir sonraki başlangıçta tekrar dener. Multron Download Manager çalışırken bulunan sürümler arka planda indirilir ve kapatıldığında kurulur. Geliştirme sürümleri asla kendilerini güncellemez.
- **Güncellemeler tek yerde** — *Ayarlar → Güncellemeler ve Hakkında*, uygulamayı, yt-dlp'yi, FFmpeg'i, Deno'yu, tarayıcı eklentisini ve IP filtre listesini; her birinin ne işe yaradığı, kurulu ve en yeni sürümü ve durumuyla (güncel, güncelleme var, kurulu değil, sistemden) listeler. Her birinin kendi *Otomatik güncelle* anahtarı ve *Şimdi güncelle* butonu vardır; sayfa her açıldığında yeniden kontrol eder. *Tüm güncellemeler* (varsayılan), *Yalnızca büyük güncellemeler* veya *Yalnızca küçük güncellemeler* seçilebilir, yeni sürüm önerilmeden önce birkaç gün beklenebilir, bir sürüm atlanabilir ve yenilikler önceden okunabilir.
- **Topluluk bağlantıları** — *Ayarlar → Güncellemeler ve Hakkında* içindeki Discord ve Patreon butonları [Multron Download Manager Discord sunucusunu](https://discord.gg/xXmQw3MUAR) ve [Patreon üzerindeki Multron Download Manager sayfasını](https://www.patreon.com/cw/multron) açar.
- **Dil dosyalarından diller** — varsayılan olarak Windows / macOS / Linux dilini takip eder (çeviri olmadığında İngilizce) — 37 dil: İngilizce, Türkçe, Almanca, Fransızca, İspanyolca, İtalyanca, Portekizce (Brezilya), Rusça, Japonca, Çince (Basitleştirilmiş), Çince (Geleneksel), Korece, Lehçe, Felemenkçe, Ukraynaca, Çekçe, İsveççe, Rumence, Macarca, Yunanca, Endonezce, Vietnamca, Tayca, Hintçe, Bengalce, Malayca, Danca, Fince, Norveççe (Bokmål), Bulgarca, Slovakça, Hırvatça, Sırpça, Litvanca, Katalanca, Farsça ve Arapça (ikisi de sağdan sola); bir dil elle de seçilebilir. Çeviriler programın yanındaki düz `lang/<code>.ini` dosyalarıdır, bu yüzden yeniden derlemeden dil eklenebilir (bkz. [Çeviri yapma](#çeviri-yapma)).

</details>

## Karşılaştırma

### Hız testi

Aralık 2026'da tek bir bilgisayarda test edildi (VirtualBox sanal makinesinde Windows 11). Dosya, birçok indirme sitesi gibi her bağlantıya en fazla **2 MB/s** veren yerel bir test sunucusundan geldi; bu yüzden sonuçlar internet hattının hızını değil, her programın bağlantılarını ne kadar iyi kullandığını gösterir. Her program yeni kuruldu ve son satır dışında varsayılan ayarlarıyla kullanıldı. Multron 1.4.0 sürümünün indirme motoruyla (beş ölçümün ortancası), diğerleri Aralık 2026'daki sürümleriyle ölçüldü. Süreler ilk bayttan son bayta kadar saniyedir; düşük olan daha iyidir ve her satırın en hızlısı kalındır.

| Test | Multron | IDM | FDM | XDM | AB DM | Mister DM | Tarayıcı¹ |
| --- | :-: | :-: | :-: | :-: | :-: | :-: | :-: |
| 200 MB dosya | **4,5** | 13,5 | 6,3 | 12,6 | 12,5 | 12,5 | 100 |
| 200 MB, her üç bağlantıdan biri 10 kat yavaş | **5,8** | 21,3 | 13,5 | 22,9 | 35,8 | 13,5 | 100 |
| 200 MB, sunucu yalnızca 4 bağlantıya izin veriyor | 25,5 | 25,0 | 24,8 | 25,0 | 24,4 | 25,4 | 100 |
| ↳ sunucunun reddettiği istekler (az olan daha nazik) | 13 | 36 | **6** | 112 | 98 | 26 | 0 |
| 1 GB dosya, her programın izin verdiği en fazla bağlantı² | 5,7 (100) | – | – | 5,5 (100) | 5,1 (100) | **4,0** (128) | ≈ 500 |

<sub>¹ Tek bağlantı, tarayıcının indirdiği gibi (curl ile ölçüldü; 1 GB süresi hesaplandı). ² Parantez içinde bağlantı sayısı. IDM en fazla 32'ye izin veriyor, FDM'nin bağlantı ayarına da test sırasında ulaşılamadı; bu yüzden ikisi bu satırda ölçülmedi.</sub>

Sayılar ne diyor:

- Varsayılan ayarlarla sıradan bir dosyada **tarayıcıdan yaklaşık 22 kat**, 100 bağlantıyla **yaklaşık 95 kat daha hızlı**, çünkü her bağlantı kendi 2 MB/s'sini ekliyor.
- **İlk testi Multron kazanıyor:** FDM gibi büyük dosyaları 16 bağlantıyla başlatıyor, sonra işe yaradıkça bağlantı ekliyor (sonunda 32 ile 48 arası). 8'de kalan programlar neredeyse üç kat uzun sürüyor.
- **Yavaş bağlantılar:** en hızlısı Multron, çünkü yavaş bağlantıları yeniden kuruyor ve yenilerini ekliyor; FDM ve Mister DM de yavaş bağlantıların indirmeyi geciktirmesine izin vermiyor, IDM, XDM ve özellikle AB DM ise sonda onları bekliyor.
- **En fazla bağlantıyla Mister DM en hızlısı**, çünkü dosya başına 128 bağlantıya izin veriyor; 100'er bağlantıyla Multron ve AB DM aşağı yukarı eşit.
- **Az bağlantıya izin veren sunucular:** her program aynı sürede bitiriyor, ama Multron yalnızca 13 kez (büyük dosyayı başlattığı 12 fazla bağlantının her biri için yaklaşık bir kez; sonra tam 4'te kalıyor), FDM 6 kez reddediliyor; XDM ve AB DM ise yaklaşık 100 kez. Reddedilen istekleri sayan sunucular, denemeyi sürdüren bir programı engelleyebilir.
- Gerçek indirmeler hattınıza, sunucuya ve diske de bağlıdır. Bu sayılar programları karşılaştırır, bir hız vaat etmez.

### Özellikler

| | Multron | IDM | FDM | XDM | AB DM | Mister DM |
| --- | :-: | :-: | :-: | :-: | :-: | :-: |
| Fiyat ve lisans | Ücretsiz, GPL-3.0 | Ücretli (deneme) | Ücretsiz | Ücretsiz, GPL-2.0 | Ücretsiz, Apache-2.0 | Ücretsiz, GPL-3.0 |
| Windows · macOS · Linux | ✓ ✓ ✓ | Yalnızca Windows | ✓ ✓ ✓ | Windows, Linux | ✓ ✓ ✓ | ✓ (macOS deneysel) |
| Dosya başına bağlantı (varsayılan; en fazla) | 8 (büyük dosyalarda 16), kendiliğinden artar; 100 | 8; 32 | 16 | 8; testte 100 | 8; testte 100 | 8; 128 |
| Yerleşik torrent istemcisi | ✓ | – | ✓ | – | – | ✓ |
| YouTube ve diğer sitelerden video | ✓ 1.800+ site, 12K'ya kadar | açık sayfadan | ✓ | ✓ | – | ✓ |
| Tarayıcı eklentisi | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Telefondan uzaktan kontrol | ✓ QR koduyla | – | – | – | – | ✓ |
| İndirmeler yalnızca tek bağdaştırıcıdan (VPN) | ✓ | – | – | – | – | ✓ |
| Otomatik arşiv çıkarma | ✓ yerleşik | – | – | – | – | ✓ (7z ve RAR 7-Zip ile) |
| SHA-256 kontrolü | ✓ | – | – | – | – | ✓ |
| Bulutta kötü amaçlı yazılım taraması | ✓ (test aşamasında) | – | – | – | – | – |
| Silinen dosyaları parçalama | ✓ | – | – | – | – | – |

<sub>– sunulmuyor veya programın Aralık 2026'daki kendi özellik listesinde geçmiyor demektir. Eskimiş bir bilgi mi var? Lütfen [bir issue açın](https://github.com/Multron-Community/Multron-Download-Manager/issues).</sub>

## Tarayıcı eklentisi

Eklenti (Chromium tabanlı tüm tarayıcılar — Chrome, Edge, Brave, Opera, Vivaldi, Arc, Dia… — ve Firefox ile türevleri) indirmeleri uygulamaya gönderir:

- **Her tarayıcı indirmesini devralır** — dosya bağlantılarına tıklamalar doğrudan Multron Download Manager'a gider, böylece tarayıcı bunları asla başlatmaz; başka bir şekilde başlatılan indirmeler (betikler, yönlendirmeler, formlar) göründükleri anda duraklatılır, Multron Download Manager'a teslim edilir ve tarayıcıdan kaldırılır. Gerçek dosya URL'si, yönlendiren (referrer) ve çerezler aktarılır, böylece oturum açılmış indirmeler çalışır.
- **Kapatıldığında Multron Download Manager'ı başlatır** — uygulama çalışmıyorsa eklenti yerel mesajlaşma (native messaging) aracılığıyla tepside başlatır (Chrome, Edge, Brave, Vivaldi, Chromium ve Firefox; Multron Download Manager ilk çalıştığında kendini kaydeder) ve ardından indirmeyi teslim eder. Yalnızca uygulama başlatılamazsa tarayıcı dosyayı kendisi indirir.
- **Uygulama yoksa kurulum sayfasına yönlendirir** — Multron Download Manager kurulu değilse açılır pencere bunu söyler ve [Kurulum](#kurulum) bölümünü açan bir *İndir ve kur* butonu gösterir; eklentiden başlatılan bir indirme de bu bölümü açar (en fazla 10 dakikada bir), eklentiyi uygulama olmadan kurmak da. Uygulama kurulu ama kapalıysa durumun yanındaki *Aç* butonu onu başlatır.
- **Her buton bir isim gösterir** — bir oynatıcıdaki *İndir* butonu ile dosya ve müzik sayfalarındaki Multron Download Manager butonu her sitede neyin indirileceğini söyler (`İndir: <başlık>`). İsim sitenin kendisinden (YouTube, Shorts, Reddit, X, TikTok…), temizlenmiş sekme başlığından, sayfanın `og:title` bilgisinden, bağlantıdaki dosya adından veya sitenin resmi oEmbed başlığından (YouTube, Vimeo, TikTok, SoundCloud, Dailymotion, Reddit, X) gelir; bunların hepsi boşsa site adına geri döner, böylece buton asla boş kalmaz. Aynı isim indirme ile birlikte Multron Download Manager'a gönderilir ve sayfayı yeniden yüklemeden videoları değiştirdiğinizde YouTube'u takip eder.
- Kalite menüsü ile herhangi bir sitede **oynatıcının yanında "Video indir" butonu** (sayfanın üzerinde istediğiniz yere sürükleyebilirsiniz). Akışlarda (Reddit, Instagram, X, YouTube, TikTok, Facebook) her video kendi gönderisine çözümlenir. Reddit videoları oynatıcının HLS akışından alınır, oturum açmadan çalışır ve gönderi başlığına göre adlandırılır. Butonu sayfada istediğiniz yere sürükleyin (konumu site başına hatırlanır; çift tıklama geri koyar) ve kalite menüsü her kalitenin boyutunu gösterir.
- **Bu sayfadaki tümünü indir** (açılır pencere veya bağlam menüsü) — sayfadaki her videoyu, görseli, ses dosyasını, dosya bağlantısını, magnet bağlantısını ve gönderiyi toplar. Sizin için sonsuz akışları kaydırabilir (5 / 20 / 60 ekran) ve site eski gönderileri kaldırırken gördüklerini tutar. Reddit galerileri orijinal boyutundaki görseller olarak gelir, X görselleri `name=orig` olarak gelir ve reklamlar ile tanıtılan gönderiler atlanır. Reddit'te ayrıca insanların **yorumlar içinde** paylaştıklarını da toplar: oynatıcılar, videolar, GIF'ler, görseller ve video bağlantıları (v.redd.it, YouTube, Streamable, Imgur, RedGIFs, X, Instagram, TikTok…), her biri gönderi ve yorum yapanın adıyla adlandırılır. `v.redd.it` bağlantıları akışlarından indirilir, böylece oturum açmadan çalışırlar. Multron Download Manager ardından bir seçici açar:
  - sayılar içeren tür filtreleri (videolar, görseller, sesler, dosyalar, gönderiler) ve bir isim/adres araması;
  - tümünü seç, hiçbirini seçme veya tersine çevir ve zaten Multron Download Manager'da bulunan öğeleri gizle;
  - her medya öğesi için tek bir video kalitesi;
  - sayfanın adını taşıyan bir klasöre kaydet ve isteğe bağlı olarak her şeyi duraklatılmış olarak ekle.
- **Tam ekran videolarda küçük indirme simgesi** — geniş buton yerine, sol üst köşede oynatıcının kontrolleriyle birlikte kaybolan yuvarlak bir simge. Üzerine gelindiğinde gösterilen × simgesi o sayfada gizler; *Ayarlar → Tarayıcı Entegrasyonu → Tam ekran videolarda indirme simgesini göster* seçeneği her yerde kapatır.
- **Dosya barındırma sayfalarında "Multron Download Manager" butonu** (Google Drive, MEGA, MediaFire, Dropbox, Pixeldrain).
- **Uygulamadan yönetin** — *Ayarlar → Tarayıcı Entegrasyonu* kurulu tarayıcılarınızı (her biri bir *Eklenti kur* butonu ile) ve bağlı her eklentiyi gösterir. *Yeniden Kur* kurulum asistanını açar; *Tarayıcıdan kaldır* eklentinin kendini kaldırmasını sağlar (tarayıcı açıkken yarım dakika içinde); *Tamamen kaldır* her tarayıcıdan kaldırır, tüm bağlantıları unutur ve tekrar bir eklenti bağlayana kadar kapalı kalan Multron Download Manager'ın yerel mesajlaşma kaydını siler.
- **Kendi görünümü** — açılır penceredeki *Görünüm* bölümü temayı (Multron'u takip et, Sistem, Açık, Koyu), vurgu rengini (Multron'u takip et, hazır renkler veya özel renk) ve video butonu stilini (Cam veya Düz) ayarlar. Seçim, uygulamanın teması değişse de korunur; *Multron'u takip et* uygulamanın görünümünü kullanır ve uygulama kapalıyken son bilineni hatırlar, *Sistem* işletim sistemini anında takip eder.
- **Uygulama ile birlikte güncellenir** — tarayıcılar paketlenmemiş veya geçici bir eklentiyi dosyaları değiştiğinde yeniden yüklemez, bu nedenle eklenti her bağlandığında uygulamanın sürümünü kontrol eder ve uygulama daha yeniyse (sürüm başına bir kez) güncellenen klasörden kendini yeniden yükler. AppImage ve Flatpak tarayıcıları, Multron Download Manager her başladığında yenilenen eklentinin bir kopyasını kullanır.
- **Listelediğiniz dosya türlerini devralmaz** — açılır penceredeki *Şu dosya türlerini devralma* (örneğin `pdf torrent`) bu indirmeleri tarayıcıya bırakır.
- **37 dil** — açılır pencere, menüler, butonlar ve bildirimler uygulamanın dilini kullanır (uygulamadaki 37 dilin aynısı).
- Multron'da **magnet bağlantılarını** açar. Sayfa bağlantıyı bir link ve düz metin olarak bölse, bir çerçevenin içine koysa, bir betikle açsa ya da siz orta tuşla tıklasanız da yakalanır. Dosya adı `.torrent` ile biten bir indirme, tarayıcı indirmelerini devralma kapalı olsa da torrent olarak gönderilir. Bir sayfa, siz tıklamadan magnet bağlantısı gönderemez.
- Bağlam menüsü: *Bağlantıyı indir*, *Bağlantıdan video/ses indir*, *Bu medyayı indir*, *Bu sayfadaki videoyu indir*, *Bu sayfadaki tümünü indir*, *Seçilen bağlantıyı indir*.
- Açılır pencere (Popup): bağlantı durumu, mevcut sayfa için hızlı kalite seçici, kaydırma derinliği ile *Tümünü indir…*, bağlantı yapıştırma kutusu ve seçenekler (minimum dosya boyutu, atlanacak alan adları, port).

<details>
<summary><b>Eklentiyi kurma — kurulum asistanı çoğunu halleder</b></summary>

Yan çubukta **Tarayıcı eklentisi** seçeneğine tıklayın (ilk başlangıçta da açılır):

1. Tarayıcınızı seçin — Multron Download Manager kurulu olanları listeler: Chrome (Beta, Dev, Canary dahil), Edge (Beta, Dev, Canary dahil), Brave, Opera, Opera GX, Vivaldi, Chromium / Ungoogled Chromium, Arc, Dia, Yandex, Naver Whale, Thorium, Supermium, Cent, Comodo Dragon, Epic, Avast / AVG / CCleaner Secure Browser, Sidekick, Wavebox, Firefox (Developer Edition ve Nightly dahil), LibreWolf, Waterfox, Floorp, Zen ve Mullvad Browser. Windows'ta ayrıca sisteme kayıtlı diğer tarayıcıları (Ayarlar → Varsayılan uygulamalar) nerede kurulu olurlarsa olsunlar bulur ve Chromium tabanlı olanları Firefox tabanlı olanlardan dosyalarına göre ayırır.
2. Tarayıcıyı asistandan açın:
   - **Chromium tarayıcılar:** **Chrome Web Mağazası'nı aç** butonuna basın. Seçtiğiniz tarayıcıda eklentinin [Chrome Web Mağazası](https://chromewebstore.google.com/detail/hgkcmkfmkomikbfpgihbmilcbmbejlme) sayfası açılır.
   - **Firefox ve türevleri:** **Firefox Eklentileri’ni aç** butonuna basın. Seçtiğiniz tarayıcıda eklentinin [Mozilla Eklentileri](https://addons.mozilla.org/firefox/addon/multron-download-manager/) sayfası açılır.
3. Tarayıcıda:
   - **Chromium tarayıcılar:** **Chrome'a ekle** (bazı tarayıcılarda burada kendi adları yazar), ardından **Uzantı ekle** butonuna tıklayın. Eklenti kurulu kalır ve kendiliğinden güncellenir. Edge önce **Diğer mağazalardan uzantılara izin ver** diye sorar; Opera önce **Install Chrome Extensions** eklentisini önerir. Tarayıcınız Chrome Web Mağazası'nı kullanamıyorsa (örneğin Ungoogled Chromium) **Ya da uzantı klasöründen yükleyin (geliştirici modu)** bağlantısına basın: Multron Download Manager eklentiler sayfasını açar ve kendisiyle birlikte kurulan eklenti klasörünün yolunu kopyalar (güncellemeler boyunca aynı yol, her güncellemede yenilenir). **Geliştirici modunu** açın, **Paketlenmemiş öge yükle** butonuna tıklayın, yolu yapıştırın (`Ctrl+V` veya macOS'ta `⌘+Shift+G` ardından `⌘+V`) ve onaylayın — veya klasörü sayfanın üzerine sürükleyin.
   - **Firefox:** **Firefox’a ekle**, ardından **Ekle** düğmesine tıklayın. Eklenti Mozilla tarafından imzalıdır, Firefox yeniden başlayınca kaldırılmaz ve kendiliğinden güncellenir. [Son sürümdeki](https://github.com/Multron-Community/Multron-Download-Manager/releases/latest) imzalı `multron-browser-extension-firefox-v<sürüm>.xpi` dosyasını elle de kurabilirsiniz: Firefox'ta açın (veya pencereye sürükleyin) ve **Ekle**'ye tıklayın. Asistan bunu sizin için de yapabilir: **Ya da imzalı .xpi dosyasını kurun** Mozilla imzalı eklentiyi indirir, SHA-256 değerini kontrol eder ve Firefox’ta açar; **Ekle**’ye tıklarsınız, eklenti kalıcı olarak kurulur. Yalnızca bu indirme başarısız olursa asistan eklenti klasöründen geçici yüklemeyi (**Geçici Eklenti Yükle…**) önerir; Firefox geçici eklentileri kapanınca kaldırır.
4. Eklenti kendiliğinden bağlanır — Multron'da **İzin ver** butonuna basın. Asistan bağlandığında gösterir.

**Linux üzerinde Flatpak tarayıcıları** (Flathub: Chrome, Chromium, Ungoogled Chromium, Edge, Brave, Opera, Vivaldi, Yandex, Firefox, LibreWolf, Waterfox, Floorp ve Zen) da bulunur ve *(Flatpak)* olarak listelenir. Asistan bunları `flatpak run` ile açar ve eklentiyi korumalı alandaki (sandbox) tarayıcının her zaman okuyabileceği kendi klasörüne (`~/.var/app/<uygulama kimliği>/`) kopyalar. İndirmeler hemen çalışır, çünkü eklenti uygulamaya `127.0.0.1` üzerinden ulaşır. Eklentinin kapalıyken Multron Download Manager'ı da başlatmasına izin vermek için tarayıcının korumalı alanının dışındaki programları başlatma iznine ihtiyacı vardır; asistan komutu gösterir, örneğin `flatpak override --user --talk-name=org.freedesktop.Flatpak org.mozilla.firefox` ve tarayıcının korumalı alanını esnettiği için bunu bir kez kendiniz çalıştırırsınız.

**Linux üzerinde Snap.** Bağlantılar ve tarayıcı indirmeleri Snap sürümüne `127.0.0.1` üzerinden hemen ulaşır. Eklenti, kapalı olan Snap sürümünü başlatamaz; çünkü bir Snap tarayıcıların klasörlerine yazamaz. Önce Multron Download Manager'ı kendiniz başlatın. Aynısı Windows'taki Microsoft Store sürümü için de geçerlidir.

En kolay yol resmî mağaza sayfasıdır: Chromium tarayıcılar için [Chrome Web Mağazası](https://chromewebstore.google.com/detail/hgkcmkfmkomikbfpgihbmilcbmbejlme), Firefox için [Mozilla Eklentileri](https://addons.mozilla.org/firefox/addon/multron-download-manager/). Microsoft Edge'in de Microsoft Edge Eklentileri'nde kendi sayfası olacak *(incelemede)*; o zamana kadar Edge eklentiyi Chrome Web Mağazası'ndan kurar. Mağazadan kurulan kopyalar kurulu kalır ve kendiliğinden güncellenir. Eklentiyi elle yüklemek yalnızca mağazayı kullanamayan tarayıcılar için gerekir; tarayıcılar diğer programların paketlenmemiş eklentileri sessizce kurmasına izin vermez, bu nedenle orada tarayıcının kendi *Paketlenmemiş öge yükle* adımı elle kalır. Her sürümden gelen eklenti zip dosyası (`multron-browser-extension-chromium-v<sürüm>.zip` / `-firefox-`) aynı şekilde çalışır.

Eklenti, uygulama ile yalnızca `[http://127.0.0.1:6801](http://127.0.0.1:6801)` üzerinden konuşur (port her iki tarafta da yapılandırılabilir).

</details>

## Komut satırı

`multron` komutu Multron Download Manager'ı bir terminalden ya da betikten yönetir. Çalışan uygulamayla konuşur (kapalıysa onu sistem tepsisinde başlatır); bu yüzden komut satırından eklenen indirmeler pencerede görünür ve aynı motoru, bağlantıları ve ayarları kullanır — hız pencereden eklemekle aynıdır.

```sh
multron add https://example.org/file.iso --folder D:\Indirilenler --connections 16
multron add "https://www.youtube.com/watch?v=…" --quality 1080 --format mp4
multron add magnet:?xt=urn:btih:… ./linux.torrent --paused
multron list                      # kimlik, durum, ilerleme, hız ve ad
multron pause 3f9a                # kimlik ilk birkaç karakterine kısaltılabilir
multron resume --all
multron wait 3f9a                 # bitene kadar bekler (çıkış kodu 0 = bitti)
multron limit 2M                  # genel hız sınırı; `multron limit off` kaldırır
multron remove 3f9a --delete-files
multron status --json             # veri yazdıran her komutta --json vardır
```

`multron help` tüm komutları ve seçenekleri listeler. Çıkış kodları: 0 bitti, 1 başarısız, 2 yanlış kullanım, 3 uygulama çalışmıyor (`--no-start` ile). Listede zaten olan bir bağlantı, `--again` eklenmedikçe ikinci kez eklenmez.

| Nereden kuruldu | Komut |
| --- | --- |
| Windows kurulum programı | `multron` — kurulum programı klasörünü PATH'e ekler (*multron komutunu PATH'e ekle* seçeneği, varsayılan olarak açık) |
| Windows taşınabilir zip | program klasöründeki `multron.exe` |
| Microsoft Store | `multron-download-manager <komut>` |
| `.deb` / `.rpm` / Snap | `multron-download-manager <komut>` |
| AppImage | `./<dosya>.AppImage <komut>` |
| Flatpak | `flatpak run io.github.Multron_Community.MultronDownloadManager <komut>` |
| macOS | `"/Applications/Multron Download Manager.app/Contents/MacOS/multron-download-manager" <komut>` |

`multron` ile `multron-download-manager <komut>` aynıdır; yalnızca `multron` komutsuz bir bağlantı da alabilir (`multron https://…`). Komut satırı yalnızca `127.0.0.1` üzerinde, rastgele bir bağlantı noktasında dinler ve yalnızca uygulamanın veri klasöründeki `cli.json` dosyasına yazdığı anahtarı taşıyan isteklere yanıt verir (kullanıcı klasörünüzde; taşınabilir sürümde programın yanındaki `data` klasöründe). Tarayıcılar ve başka bilgisayarlar onu kullanamaz.

## Güvenlik ve gizlilik

Bir güvenlik sorunu mu buldunuz? Lütfen herkese açık bir issue yerine [SECURITY.md](SECURITY.md) dosyasında anlatıldığı gibi gizli olarak bildirin.

- Tarayıcı köprüsü yalnızca `127.0.0.1` adresini dinler. Web sayfalarından gelen istekler reddedilir; yalnızca tarayıcı eklentisi kaynakları kabul edilir ve her eklenti uygulamada bir kez onaylanmalıdır (*Ayarlar → Güvenlik* bunları listeler ve iptal eder).
- Eklenti tarafından gönderilen çerezler yalnızca o indirme için kullanılır ve yalnızca medya indirmeleri için saklanır (indirme tamamlandığında silinen geçici bir çerez dosyası olarak; *Saklanan tarayıcı çerezlerini temizle* kalanları kaldırır).
- TLS sertifikaları varsayılan olarak doğrulanır ve yalnızca TLS 1.2 veya daha yenisi kabul edilir.
- **HTTPS → HTTP yönlendirmeleri engellenir (varsayılan olarak açık):** şifrelenmemiş bir adrese yönlendiren güvenli bir bağlantı durdurulur, böylece dosya yolda değiştirilemez. Güncellemeler ve araç indirmeleri her zaman bu kuralı kullanır.
- **Dosya adı sahtekarlığı koruması:** sağdan sola yazma değiştirme (RLO) ve diğer görünmez karakterler dosya adlarından kaldırılır ve uzun boşluklar daraltılır, böylece `invoice[RLO]fdp.exe` veya `report.pdf           .exe` bir belge gibi davranamaz. Ayrılmış Windows adları ve yol karakterleri eskisi gibi değiştirilir.
- Linux ve macOS üzerinde veri ve ayarlar klasörleri (indirme geçmişini ve çerezleri tutan) yalnızca sizin kullanıcı hesabınız tarafından okunabilir.
- **Çerezler unutulur (varsayılan olarak açık):** tarayıcının indirmeyle gönderdiği oturum çerezleri, indirme bitince kayıtlı listeden silinir. Başka bir siteye yönlendirme bu çerezleri asla almaz.
- **Kendi ağınız kapalı kalır:** internetten gelen bir indirme ev veya iş yeri ağınızdaki bir adrese yönlendirirse durdurulur; uzaktan kontrol de siz değiştirmedikçe yalnızca kendi ağınızdaki cihazlara yanıt verir.
- **Komutlar dosya adını veri olarak alır:** indirmeden sonra çalıştırdığınız program dosya adını, başka bir komuta dönüşemeyecek biçimde alır.
- **SmartScreen / Gatekeeper (varsayılan olarak açık):** tamamlanan dosyalar "internet üzerinden indirildi" işaretini alır (Windows'ta Web İşareti, macOS'ta karantina bayrağı), böylece sistem açıldıklarında tarayıcı indirmelerini kontrol ettiği şekilde bunları kontrol eder; çoklu dosyalı torrentlerin ve medya indirmelerinin her dosyası işaretlenir. Multron Download Manager, SmartScreen'in etkin olup olmadığını okur; kapatıldığında veya eksik olduğunda (örneğin değiştirilmiş bir ISO'dan kaldırılmış), *Ayarlar → Güvenlik* bir uyarı gösterir ve seçenek kapatılır.
- **Antivirüs uyarısı:** Multron Download Manager kendi antivirüs taramasını çalıştırmaz; antivirüsünüz indirmeleri her zamanki gibi kontrol eder. İndirilirken bir dosyayı engellediğinde veya hemen ardından kaldırdığında (örneğin *dosya virüs içeriyor*), indirme **Antivirüsünüz tarafından engellendi** olarak işaretlenir ve bir bildirim görünür. Yalnızca *erişim engellendi* hatası bir tehdit olarak bildirilmez, çünkü genellikle başka bir programdan veya korumalı bir klasörden kaynaklanır.
- Otomatik güncellemeler yalnızca bu deponun GitHub sürümlerinden gelir ve yalnızca imzaları doğrulandıktan sonra kurulur (aşağıya bakın).
- Torrent gizlilik seçenekleri arasında SOCKS5 vekil sunucusu, arabirim bağlama, IP filtreleri ve DHT / LSD / izleyicileri devre dışı bırakma yer alır. Windows'ta torrent sitesi aramaları ve `.torrent` indirmeleri ayrı bir `multron-http-helper.exe` tarafından yapılır. Böylece VPN'in bölünmüş tünel (split tunneling) özelliğiyle bunlar VPN içinde kalırken `multron-download-manager.exe` ve eş bağlantıları VPN dışında kalabilir.

<details>
<summary><b>Multron Cloud kötü amaçlı yazılım taraması (test aşamasında) — nasıl çalışır</b></summary>

- **Multron Cloud taraması (test aşamasında, tüm platformlar):** tamamlanan indirmeler, antivirüsünüzden ayrı olarak Multron Cloud (viruskov.com OPEN-EDR motoru) ile taranabilir ve kendine ait bir **Multron Cloud** rozeti olarak gösterilir. Tüm dosyaların SHA-256 parmak izleri önce gruplar halinde gönderilir ve gelen her yanıt geldiği anda kullanılır; yalnızca bulutun görmediği dosyalar, en küçüğü ilk sırada olacak şekilde yüklenir. Bulutun gördüğü ancak sınıflandıramadığı (*bilinmeyen*) bir dosya, bu bilgisayar son 24 saat içinde analiz ettirmediği sürece taze bir analiz için tekrar yüklenir. Daha büyük dosyalar yalnızca karma ile kontrol edilir. Tam yol gönderilmez ve klasördeki kullanıcı adı `%USERPROFILE%` ile değiştirilir. Bir indirme zararlı veya şüpheli bulunduğunda, indirildiği adres ve geldiği sayfa SHA-256 değeriyle birlikte gönderilir; böylece viruskov.com yeni zararlı yazılım sitelerini bulup engelleyebilir. Adresteki `?` sonrası kısım, kullanıcı adı ve parola ile bilgisayarınızdaki ya da yerel ağınızdaki adresler asla gönderilmez; temiz dosyalar için hiçbir şey gönderilmez. *Ayarlar → Multron Cloud → Tehditlerin indirme adresini gönder* bunu kapatır (varsayılan olarak açık). [Bulut Kötü Amaçlı Yazılım Taraması Lisans Sözleşmesi](MULTRON_CLOUD_EULA.md) bir kez, değiştiğinde de yeniden sorulur.
  - **Kötü amaçlı yazılım tara butonu (varsayılan olarak açık):** arşivlerin içindekiler dahil her dosyayı taramak için tamamlanan bir indirmenin yanındaki veya *Torrentler* bölümündeki bir torrentin üzerindeki butona basın. Bulut Kötü Amaçlı Yazılım Tarama Lisans Sözleşmesi yalnızca ilk seferde sorulur. Varsayılan olarak 100 MB'a kadar olan dosyalar yüklenir; sınır düşürülebilir. Buton *Ayarlar → Multron Cloud* bölümünde gizlenebilir.
  - **Tarama penceresi:** butonla başlatılan her tarama (tek bir dosya, bir torrent veya bir klasör) ilerlemeyi, geçen ve kalan süreyi, kaç dosyanın yüklendiğini (ve ne kadar) ve kaçının parmak iziyle zaten bilindiğini, mevcut dosyaya ne olduğunu (parmak izi, bulut araması, yüzdesiyle yükleme, analiz), sayaçları (temiz, tehditler, şüpheli, taranmadı), boyutu, sonucu ve nasıl kontrol edildiğiyle birlikte kontrol edilen her dosyanın canlı bir listesini (tarama bitince klasöre ve arşive göre gruplanır, tehditler önce gelir) ve her tehdidi bulunur bulunmaz her biri için *Klasörde göster* ile birlikte gösteren bir tarama penceresi açar. Hiçbir dosya taranamadığında (örneğin bulutun parmak izini bilmediği yükleme sınırından büyük bir dosya), pencere *Tehdit bulunamadı* yerine nedeni ile birlikte *Taranmadı* der. Tarama durdurulabilir veya arka planda çalışmaya devam ettirilebilir; indirmenin Multron Cloud rozetine tıklamak pencereyi tekrar açar.
  - **Tümünü tara (buton varsayılan olarak açık):** araç çubuğundaki *Tümünü tara* butonu, tamamlanan her indirmeyi tek seferde (50.000 dosyaya kadar) aynı pencerede tarar ve her tehdidi ait olduğu indirmeyle birlikte listeler. Her indirmenin kendi Multron Cloud rozeti bittiğinde güncellenir. Her iki buton da *Ayarlar → Multron Cloud* bölümünde ayrı ayrı gizlenebilir.
  - **Antivirüs gibi bir ayar sayfası:** *Ayarlar → Multron Cloud* korunup korunmadığınızı, kaç dosyanın tarandığını, kaç tehdidin bulunduğunu ve karantinada olduğunu, son taramanın ne zaman yapıldığını tek bakışta gösterir. Buradan bilgisayarınızdaki dosyaları veya bir klasörü tarayabilir ve bulut bağlantısını deneyebilirsiniz. Koruma, tarama, karantina, tarama geçmişi ve gelişmiş ayarlar ayrı sekmelerdedir.
  - **Zamanlanmış tarama (varsayılan olarak kapalı):** biten tüm indirmeler her gün, her hafta veya her ay yeniden taranır, böylece sonradan bilinen tehditler de bulunur. *Hiç tarama* listesindeki klasörler ve dosya türleri atlanır.
  - **İndirmeden önce adresleri denetle (varsayılan olarak kapalı):** bilinen zararlı adresler indirme başlamadan durdurulur. `?` işaretinden sonraki kısım ve kendi ağınızdaki adresler asla gönderilmez.
  - **Yanlış sonucu bildir:** bir tehditteki *Bu dosya güvenli* düğmesi veya diğer dosyalardaki bildirme düğmesi dosyanın adını, SHA-256 değerini ve notunuzu analistlere gönderir. Karantinadan geri yüklediğiniz bir dosya yeniden karantinaya alınmaz.
  - **Kararlı bağlantı:** bağlantı her 20 saniyede bir ping ile canlı tutulur, böylece yavaş bir analiz kesilmez. Kopan bir bağlantı otomatik olarak yeniden açılır (2, 4, 8, 15 ve 30 saniye sonra, 4 dakikaya kadar) ve her dosya 3 defaya kadar denenir. Bulutun başka bir tarama için hala analiz ettiği bir dosya en fazla 1 dakika, bir analiz ise en fazla 3 dakika beklenir; böylece bir dosya *taranmadı, daha sonra tekrar tarayın* olarak işaretlenir ve taramanın geri kalanı devam eder. Bağlantıyı reddeden bir sunucu yeniden denenmez.
  - **Hız (Ayarlar → Multron Cloud → Gelişmiş):** varsayılan olarak 4 adede kadar bağlantı (1 ila 8): biri parmak izlerini kontrol ederken diğerleri yükler, her biri sunucunun izin verdiği kadar dosyayı analizde tutar. *Yüklemeleri sıkıştır* (varsayılan olarak açık) bilinmeyen dosyaları gönderilmeden önce Brotli ile paketler, bu da yavaş bağlantılarda yardımcı olur; zaten paketlenmiş dosyalar (arşivler, kurulum dosyaları, medya) oldukları gibi gönderilir. *Dosya parmak izlerini hatırla* (varsayılan olarak açık) son taramadan bu yana değişmeyen dosyaları tekrar karma işlemine tabi tutmaz.
  - **Otomatik tarama (varsayılan olarak açık):** tamamlanan indirmeleri kendisi tarar, ancak yalnızca seçtiğiniz dosya türlerini tarar. Bulut Kötü Amaçlı Yazılım Tarama Lisans Sözleşmesi Multron Download Manager başladığında sorulur; reddetmek otomatik taramayı kapatır. Seçimler ve varsayılanlar sistemi takip eder: programlar ve betikler varsayılan olarak seçilidir (Windows: `.exe`, `.msi`, `.msix`, `.dll`, `.scr`, `.bat`, `.cmd`, `.ps1`, `.vbs`, `.js`, `.lnk`, `.reg` ve daha fazlası; macOS: `.dmg`, `.pkg`, `.command`, `.sh`, `.py`, `.scpt` ve daha fazlası; Linux: `.AppImage`, `.deb`, `.rpm`, `.run`, `.sh`, `.py`, `.flatpakref` ve daha fazlası). Arşivler, disk görüntüleri, belgeler veya başka herhangi bir tür eklenebilir veya her şeyi taramak için **Tüm dosyalar** seçilebilir. *Biten torrentlerin her dosyasını tara* (varsayılan olarak açık), dosya türü ne olursa olsun bir torrentin bütün klasörünü denetler. Varsayılan olarak 15 MB'a kadar olan dosyalar yüklenir (100 MB'a kadar ayarlanabilir).
  - **Arşivlerin içine bakar (varsayılan olarak açık):** ZIP, 7z, RAR, TAR, GZ, XZ, Zstandard ve benzeri arşivler, parçalı olanlar ve arşiv içindeki arşivler (3 düzeye kadar) dahil, özel bir klasörde açılır; içindeki her dosya denetlenir ve klasörünün altında gösterilir, örneğin `paket.zip › bin/setup.exe`. Otomatik tarama 4 GB'a kadar olan arşivleri açar, *Kötü amaçlı yazılım tara* butonunda bu sınır yoktur. Açma işlemi 20.000 dosyada, arşiv bombalarında ve disk dolmadan önce durur, klasör sonrasında silinir. İçinde tehdit bulunursa, karantina açıkken arşivin kendisi karantinaya alınır.
  - **Parola korumalı arşivler:** kilitli bir ZIP veya 7z arşivi yüklenmez, çünkü bulut içine bakamaz. İndirme **Multron Cloud: parola gerekiyor** olarak işaretlenir ve parola sorulur. Arşiv daha sonra aynı şekilde özel klasörde açılır ve içindeki dosyalar taranır. Parola hiçbir yere kaydedilmez veya gönderilmez. Kilitli RAR arşivleri henüz açılamaz; bunları WinRAR veya 7-Zip ile çıkarın ve dosyaları tarayın.
  - Sonuçlar: *temiz*, *tehdit bulunamadı* (hiçbir şey tespit edilmedi, ancak dosya henüz temiz olarak doğrulanmadı), *kısmen tarandı* (kontrol edilen dosyalarda tehdit yok, ancak bazıları kontrol edilemedi), *şüpheli* veya *tehdit*. Kontrol edilemeyen bir dosya *taranmadı* (örneğin yükleme sınırından büyük ve bulut tarafından bilinmeyen) veya *tarama bitmedi* (analiz bitmedi veya sunucu kontrol edemedi) gösterir.
  - Test sürümüdür ve yanlış pozitifler (false positive) bildirebilir, bu nedenle bir dosyayı silmeden önce tespiti kontrol edin.
  - **Bir dosyanın neden taranmadığını görün:** nedeni kendi dilinizde görmek için bir indirmedeki Multron Cloud rozetine tıklayın veya üzerine gelin (örneğin *Dosya 100 MB yükleme sınırından büyük ve bulut parmak izini bilmiyor, bu nedenle yüklenmedi* veya bir sunucu hatası). Ayrıntılar paneli, taramadan sonraki bildirim, *Bu program başlatılsın mı?* sorusu ve tarama penceresi aynı sonucu ve nedeni gösterir.
  - **İndirilen programları çalıştırmadan önce sor (varsayılan olarak açık):** indirilen bir programa (`.exe`, `.msi`, betikler, kurulum dosyaları, `.AppImage`, `.deb`, `.dmg` …) çift tıklamak veya aç butonuna basmak önce *Bu program başlatılsın mı?* diye sorar, böylece indirdiğiniz hiçbir şey yanlışlıkla çalışmaz. Soru dosyayı, boyutunu ve geldiği siteyi, Multron Cloud sonucunu ve SmartScreen / Gatekeeper işaretini gösterir; henüz taranmamış bir dosya doğrudan oradan taranabilir. Diğer dosyalar her zamanki gibi çift tıklamayla açılır. *Ayarlar → Güvenlik → İndirilen programları çalıştırmadan önce sor* seçeneğini kapatmak, programları sormadan başlatır; uygulamanın kendisi de seçenek açıkken onaylanmayan indirilen bir programı başlatmayı reddeder.

</details>

### Güncellemeler nasıl doğrulanır

<details>
<summary><b>İmzalı bildirim dosyası, SHA-256, eski sürüme dönüş koruması ve diğer kontroller</b></summary>

- **İmzalı bildirim (manifest).** Release iş akışı, sürüm ve her dosyanın SHA-256 karması ile `update.json` dosyasını yazar ve bunu bir Ed25519 anahtarı (`update.json.sig`) ile imzalar. Açık anahtar uygulamaya gömülüdür, bu nedenle bir güncelleme yalnızca imza eşleşirse kurulur. GitHub sürümündeki dosyaları değiştirebilen biri, örneğin çalınmış bir belirteç (token) ile, özel anahtar olmadan geçerli bir imza üretemez.
- **Dosyanın SHA-256 karması.** İndirilen paket, imzalı bildirimdeki SHA-256 karması ile eşleşmelidir. Karma, kurulumdan hemen önce tekrar kontrol edilir, bu nedenle bu sırada diskte değişen bir dosya reddedilir.
- **Eski sürüme dönme yok (No rollback).** İmzalanan sürüm tam olarak kurulan sürüm olmalı ve kurulu olandan daha yeni olmalıdır, bu nedenle eski bir imzalı bildirim, daha eski bir sürümü kurmak için tekrar kullanılamaz.
- **Yalnızca resmi kaynak.** Sürüm bilgileri, paket, bildirim ve imza, indirmeler için *Geçersiz TLS sertifikalarını kabul et* açık olsa bile, sertifikaları her zaman kontrol edilen ve HTTPS → HTTP yönlendirmeleri reddedilen TLS 1.2+ üzerinden `[https://github.com](https://github.com)` veya `[https://api.github.com](https://api.github.com)` adresinden gelmelidir.
- **Güvensiz durumda kapalı kalma (Fail closed).** `update.json` veya geçerli bir imzası olmayan bir sürüm kurulmaz ve açık anahtarı olmayan bir derleme hiçbir güncellemeyi kurmaz.
- **Özel klasör.** Güncellemeler ortak bir geçici klasöre değil, uygulamanın kendi önbellek klasörüne indirilir (Linux ve macOS'ta yalnızca kullanıcı hesabınız açabilir), çünkü `.deb` ve `.rpm` paketleri yönetici haklarıyla kurulur.
- **Korumalı anahtar.** Özel anahtar, yalnızca her sürüm için yöneticinin onayına ihtiyaç duyan `release-signing` GitHub ortamının bir gizli anahtarı (secret) olarak saklanır; derleme işleri bunu asla görmez.
- **Yalnızca derlenen şey imzalanır.** Derleme işleri çıktılarını iş akışı çalıştırmasının ürünleri (artifacts) olarak tutar ve sürüme asla dokunmaz. Imzalama işi taslakta olan her şeyi kaldırır, tam olarak o çalıştırmada derlenen dosyaları imzalar ve yükler ve bu sırada taslak değişirse başarısız olur.
- **Sabitlenmiş derleme araçları.** Release iş akışındaki her GitHub Action bir commit'e sabitlenmiştir ve birlikte verilen WebView2 kurulum dosyası geçerli bir Microsoft imzası taşımalıdır.
- **Derleme kaynağı (provenance).** Her dosya, hangi iş akışı çalıştırmasının ve commit'in kendisini derlediğini kaydeden bir GitHub derleme kanıtı alır: `gh attestation verify <dosya> --repo Multron-Community/Multron-Download-Manager`.
- **Tekrarlanabilir derlemeler.** Derlemeler henüz bit-bit tekrarlanabilir değildir (kurulum dosyaları ve paketler zaman damgaları içerir), bu nedenle kaynaktan yeniden derleme çalışan bir uygulama verir ancak birebir aynı dosyaları vermez. Kanıt, bir dosyanın hangi commit'ten derlendiğini gösterir ve [Kaynaktan derleme](#kaynaktan-derleme) bu commit'i kendiniz derler.
- **Güncelleme döngüsü yok.** Bu durum başlangıçtaki güncelleme, uygulama kapandığında kurulan otomatik güncelleme ve *İndir ve kur* için geçerlidir. Bir güncelleme iki kez başlatıldıysa ve uygulama hala eski sürümü çalıştırıyorsa (örneğin kurulum dosyası iptal edildiği için), 12 saat boyunca denemeyi durdurur ve uygulamayı her başlangıçta engellemek yerine güncellemenin nereden indirileceğini gösterir. *İndir ve kur* butonu her zaman tekrar dener. Release iş akışı ayrıca `Cargo.toml`, `tauri.conf.json`, `package.json` ve eklenti bildirimindeki sürüm numaraları uyuşmadığında derlemeyi reddeder, çünkü daha eski bir sürüm bildiren bir derleme kendini güncellemeye devam eder.
- **macOS karantina bayrağı.** macOS üzerinde doğrulanan güncelleme ve kurulan uygulama, imza ve SHA-256 kontrollerinden sonra "internet üzerinden indirildi" bayrağını kaldırır, böylece Gatekeeper her güncellemeyi yeni bir indirme olarak değerlendirmez ve tekrar sunmaz.
- v0.0.5'ten eski kopyalar güncellemeleri yalnızca `SHA256SUMS.txt` dosyasına göre kontrol eder; onlar için ve elle kontroller için yayınlanmaya devam etmektedir.
- **Yardımcı programlar da denetlenir.** yt-dlp yalnızca `SHA2-256SUMS` dosyası uygulamaya gömülü yt-dlp imzalama anahtarıyla (parmak izi `AC0C BBE6 848D 6A87 3464 AF4E 57CF 6593 3B5A 7581`) geçerli biçimde imzalanmışsa ve dosya bu listeyle eşleşiyorsa kurulur. Deno, yanında yayınlanan `.sha256sum` dosyasıyla eşleşmelidir. FFmpeg derlemelerinin kendi imzası yoktur; bu yüzden her gün çalışan bir iş akışı en yeni derlemeleri denetler ve sabit indirme adreslerini ve SHA-256 karmalarını yalnızca bu iş için kullanılan ayrı bir Multron Download Manager anahtarıyla imzalanmış bir listede yayınlar. Uygulama FFmpeg'i yalnızca bu listeden kurar, daha önce gördüğünden eski bir listeyi reddeder ve karmayı denetler. Bir denetim başarısız olursa hiçbir şey kurulmaz. *Ayarlar → Medya → Yardımcı programları yüklemeden önce denetle* (varsayılan olarak açık), bir denetim yardımcı programın kurulmasını engellerse bu denetimleri kapatır.

</details>

## Perde arkası

İndirme motorunun nasıl çalıştığı, Multron Download Manager ile neler indirilebildiği ve tüm ayarlara toplu bir bakış.

### İndirme motoru nasıl çalışır

```text
            test et (Range: bytes=0-0) ──► boyut, aralık desteği, dosya adı
                          │
            file.part alanını ayır (sparse) ── N aralığa böl (varsayılan 8)
                          │
    ┌────────────┬────────┴──┬────────────┐
  bağlantı 1   bağlantı 2  …  bağlantı 7  bağlantı 8    her biri: GET Range: bytes=a-b
    │            │           │            │           1 MiB arabellek → konumsal yazma
    └── boşta kalan bağlantı en yavaş aralığı devralır, hıza göre bölünür ──┘
                          │
              tüm aralıklar tamamlandı → file.part yeniden adlandır → file
                          │
              isteğe bağlı SHA-256 doğrulaması
```

- Aralıklar konumsal G/Ç (`pwrite` / `seek_write`) ile yazılır, böylece bağlantılar asla bir dosya imleci için yarışmaz.
- İlerleme birkaç saniyede bir kalıcı hale getirilir; yalnızca diske ulaşan baytlar kaydedilir, böylece bir çökmeden sonra devam etmek güvenlidir.
- Bağlantı sayısı değişiklikleri canlı olarak uygulanır: ek işçiler indirmeyi yeniden başlatmadan oluşturulur veya emekliye ayrılır.
- Aralık desteği olmayan sunucular otomatik olarak tek bir akışa geri döner.

Motorun gerçek ağ kendi kendini test etme özelliğini çalıştırın (aynı dosyayı 8 ve 1 bağlantı ile indirir, SHA-256'yı karşılaştırır ve her iki hızı da yazdırır):

```bash
cargo test --release --manifest-path src-tauri/Cargo.toml engine_network -- --ignored --nocapture
```

### Desteklenen kaynaklar

| Kaynak | Nasıl |
| --- | --- |
| Herhangi bir `http(s)` dosyası | Çoklu bağlantı motoru |
| Video/ses içeren web sayfaları (YouTube, Reddit, Instagram, X, TikTok, Facebook, Vimeo, Twitch, SoundCloud, Dailymotion, Bilibili, …) | Canlı ilerleme, oynatma listeleri, kalite hazır ayarları, eklentiden veya tarayıcıdan gelen çerezler ile yt-dlp |
| Google Drive dosyaları ve Docs/Sheets/Slides | Doğrudan indirmeye dönüştürülür (büyük dosya uyarısı işlenir) |
| MEGA dosya bağlantıları (`mega.nz/file/…#key`) | Çoklu bağlantı motoru ile indirilir ve anında şifresi çözülür |
| Dropbox, MediaFire, Pixeldrain, GitHub blob bağlantıları | Doğrudan indirme URL'lerine dönüştürülür |
| "İndirmeniz birkaç saniye içinde başlayacak" sayfaları (VideoLAN, ayna listeleri, Softpedia, Gezginler gibi program siteleri, Eclipse, Apache, …) | Uygulama sayfayı (yönlendirme, betik, indirme çerçevesi veya ayna bağlantısı) gerçek dosyaya kadar izler; site uygulamaları engelliyorsa sayfayı tarayıcı açar ve eklenti dosyayı yakalar |
| Magnet bağlantıları ve `.torrent` dosyaları/URL'leri | Yerleşik BitTorrent istemcisi |
| Tarayıcınızın indirebileceği diğer her şey | Eklenti, nihai URL + çerezleri uygulamaya teslim eder |

### Torrentler

<details>
<summary><b>Torrent istemcisinin yapabildiği her şey</b></summary>

- **Kendi bölümü:** sol üstteki geçiş *İndirmeler* ile *Torrentler* arasında geçer. Torrent listesi tam bir torrent istemcisi gibi çalışır: tümü, indirilen, paylaşılan, tamamlanan, çalışan, durdurulan, etkin, etkin olmayan, takılan, yüklemesi takılan, indirmesi takılan, denetlenen ve hatalı torrentler için sayılı filtreler; kenar çubuğunda kategoriler, etiketler ve izleyiciler (izleyicisi olmayan torrentler de); seçilebilen, sıralanabilen ve genişliği ayarlanabilen 38 sütun; sıra taşıma, kategori, zorla başlatma, sıralı indirme, önce ilk ve son parçalar, zorla yeniden denetleme, izleyicilere yeniden sorma, adı, info hash'i ya da magnet bağlantısını kopyalama ve dışa aktarma içeren sağ tık menüsü. Torrent ayarlarındaki *Torrentleri ayrı bir bölümde tut* onları normal listeye geri koyar; yalnızca birini kullanıyorsanız diğer bölüm gizlenebilir.
- **Uzun listelerde hafif:** her uzun liste (indirmeler, torrentler, bir torrentin dosyaları ve eşleri, geçmiş, RSS, arama sonuçları ve arşiv içerikleri) yalnızca ekranda görünen satırları çizer. Kaydırma her şey yüklüymüş gibi çalışır, binlerce kayıt ise belleğin küçük bir kısmını kullanır.
- **Kendi klasörleri:** başka bir klasör seçmezseniz torrentler indirme klasörünün içindeki *Torrents* klasörüne kaydedilir; *.torrent dosyalarını şuraya kopyala* her torrent dosyasının bir kopyasını saklar. *Ayarlar → Kurallar* bir dosya türünü torrentler ve normal indirmeler için farklı klasörlere gönderebilir.
- Magnet bağlantıları, `.torrent` URL'leri veya dosyaları ekleyin (sürükle ve bırak, dosya ilişkilendirmesi veya eklenti).
- Başlamadan önce hangi dosyaların indirileceğini seçin, seçimi daha sonra değiştirin ve her dosyaya **öncelik** verin (normal, yüksek, en yüksek).
- **Taşıma ve yeniden adlandırma:** sağ tık menüsünden bir torrenti veya bitmiş bir indirmeyi başka klasöre taşıyın, onu ya da içindeki dosyaları yeniden adlandırın; torrent yeni yerinden paylaşmaya devam eder. Yeni torrentler bitmemişler için ayrılan bir klasöre inip tamamlanınca taşınabilir, her zaman kendi klasörünü alabilir ya da hiç almayabilir, bitmemiş dosyaları `.!mdm` ile bitirebilir ve disk alanını baştan ayırabilir.
- **Otomatik torrent yönetimi:** torrentin klasörü kategorisini izler; tüm torrentler için veya tek tek açılır (varsayılan olarak kapalı).
- **İndirirken izleme:** arama sonuçlarındaki *İzle* ve dosya listesindeki *Oynat*, seçilen videoyu torrent inerken medya oynatıcınızda (VLC, MPC-HC, …) bir `.m3u` oynatma listesiyle açar; birden çok video varsa hangisi olduğunu sorar. Tarayıcı eklentisi magnet ve torrent bağlantılarının (`dl.php?t=…` gibi izleyici bağlantıları dahil) sağ tık menüsüne *Sistem oynatıcısında izle* ve *Tarayıcıda izle* (küçük bir oynatıcı penceresi) ekler. Oturum açtığınız sitelerdeki torrent dosyaları tarayıcı oturumunuzla alınır; site oturum açmanızı veya tarayıcı doğrulaması istediğinde bunu açıkça söyler.
- **Ayrıntı sekmeleri:** Hız grafiği, Dosyalar (dosya başına ilerleme ve seçim), Seçenekler, **Kaynaklar** (durum, ülke, ping, seed, leech, tamamlanan, bir sonraki scrape ve aralık ile her izleyici, artı DHT / LSD / gelen satırlar), **Eşler** (adres, ülke, istemci, bağlantı türü, indirilen/yüklenen ve eşi yasaklayan düğme), **Parçalar** haritası, Bilgi (karma, parça boyutu, yorum, oluşturan, magnet bağlantısı), Gizlilik, Günlük.
- Bağlantı: dinleme portu (varsayılan **22155**, TCP + UDP), uTP, UPnP, DHT, Yerel Hizmet Keşfi (LSD), eş sınırı (torrent başına varsayılan **500**). Yanıt vermeyen eşlerden 5 saniye sonra vazgeçilir, böylece motor çalışan eşlere hızlıca geçer. Sessizleşen bağlı eşler (örneğin şu anda size göndermeyen bir seed) 150 saniye boyunca bağlı kalır ve her dakika bir canlı tutma (keep-alive) alır, böylece yeni bir bağlantı olmadan tekrar göndermeye başlayabilirler. Disk yazmaları ve parça kontrolleri 32 adede kadar iş parçacığında (CPU çekirdeklerinin iki katı) çalışır, böylece birçok eşe sahip hızlı bağlantılar disk tarafından tutulmaz.
- İzleyiciler: tüm torrentler için veya torrent bazında ek izleyiciler (indirme sürerken de eklenir), *Tracker'lara yeniden sor*, izleyici sorgulama (scrape), düzenlenip kaldırılabilen izleyiciler. *Uygulamanın içinde bir tracker çalıştır* bu bilgisayarı kendi torrentleriniz için bir izleyiciye dönüştürür.
- **En hızlı izleyiciler:** uygulama yaklaşık 90 herkese açık izleyiciyi ölçer ve en hızlı cevap verenleri kullanır; bunu kendiliğinden ya da *En hızlı tracker'ları bul* düğmesiyle yapar. Aynı anda kaçına sorulacağı otomatiktir, isterseniz 128'e kadar siz seçersiniz.
- **Torrentin neden yavaş olduğunu söyler:** hız sınırı, düşük eş sınırı, cevap vermeyen izleyiciler, kapalı DHT ya da dosyanın tamamına sahip kimsenin çevrimiçi olmaması; değiştirilecek ayarı da gösterir. Kapatılabilir.
- İzin verilebilen, zorunlu tutulabilen veya kapatılabilen **şifreli bağlantı** (MSE/PE), eş değişimi (PeX), az kişide bulunan parçaların önce alınması (ya da önizleme için dosyanın sırayla veya önce ilk ve son parçalarının alınması), tek torrente özel indirme ve yükleme sınırı ve adresle eş ekleme.
- **Otomatik eklenen açık izleyiciler (varsayılan olarak açık):** özel (private) olmayan torrentler ve magnet bağlantıları tanınmış açık izleyici listesine de ([ngosang/trackerslist](https://github.com/ngosang/trackerslist), günde bir kez yenilenir ve çevrimdışı kullanım için saklanır) duyuru yapar, böylece daha fazla eş bulurlar ve daha hızlı başlarlar. Özel torrentler asla değiştirilmez.
- Besleme (Seeding): tamamlandıktan sonra beslemeye devam etme, bir paylaşım oranında ve/veya belirli bir dakika sonra durma, ardından duraklatma, kaldırma veya dosyalarla birlikte kaldırma; belirli bir süre yükleme olmayınca durma ve tek torrente özel sınırlar. Yükleme yuvaları, **süper besleme (super-seeding)** ve genel indirme/yükleme sınırları.
- **Tek torrentin kaynakları:** DHT, eş değişimi veya yerel keşfi yalnızca bir torrent için kapatın ve web kaynaklarını düzenleyin. Listede zaten bulunan bir torrenti eklediğinizde yeni izleyicilerini eklemeyi önerir.
- **Web kaynakları:** torrentin veya magnet bağlantısının (`ws=`) belirttiği web sunucularından da eşlerle birlikte indirilir ve her parça doğrulanır.
- **Kuyruklama:** maksimum aktif indirme ve besleme torrenti; geri kalanlar bekler ve sırayla başlar (oklarla yeniden sıralayın). Yeni torrentler kuyruğun başına da eklenebilir.
- **İndirirken oynat:** bir torrentteki video ve ses dosyaları doğrudan oynatıcınızda açılır, sarma desteğiyle sırayla akış yapılır (yerel, belirteç korumalı adres).
- **Torrent arama:** kenar çubuğundaki *Ara* butonu açtığınız her sitede aynı anda arar ve sonuçları seeder, boyut, tarih veya ada göre sıralanabilen tek bir listede gösterir. Torrents-CSV ve Internet Archive yerleşiktir; *Site ekle*, RSS, Atom veya Torznab akışıyla yanıt veren ve arama sözcüklerinin yerinde `{query}` bulunan her adresi kabul eder (Jackett için örneğin `http://127.0.0.1:9117/api/v2.0/indexers/all/results/torznab/api?apikey=…&t=search&q={query}`). *İndir* yeni indirme penceresini açar, böylece klasörü ve dosyaları yine siz seçersiniz. Yalnızca indirme hakkınız olan dosyaları indirin.
- **Hesap gerektiren izleyiciler:** RuTracker ve NNM-Club tarayıcı oturumunuzla aranabilir (arama kenar çubuğunda açın; tarayıcı eklentisi ve sitede bir hesap gerekir), RuTor ise doğrudan. Her biri erişimin çalışıp çalışmadığını — hazır, oturum açılmalı, tarayıcı doğrulaması gerekli, tarayıcı bağlı değil, istek sınırı veya ağ hatası — son onay zamanıyla gösterir; *Erişimi kontrol et* ve *Siteyi aç* ile oturum açmayı veya tarayıcı doğrulamasını kendiniz yaparsınız. Aramalar ve torrent dosyaları tarayıcınızdaki o sitenin bir sekmesinden geçer, çerezler tarayıcıda kalır; eklenti uygulamayı yalnızca böyle bir site açıkken yoklar ve sadece bu sitelerin arama sayfalarına ve torrent dosyalarına izin verilir.
- Bir dosyadan veya klasörden **torrent oluşturma** (izleyiciler, parça boyutu), `.torrent` dosyasını kaydetme ve hemen beslemeye başlama.
- **Yeniden kontrolü zorla** indirilen verileri tekrar doğrular; **.torrent dışa aktar** herhangi bir indirmenin torrent dosyasını kaydeder.
- **İzleme klasörü:** bir klasöre kaydedilen `.torrent` dosyaları otomatik olarak eklenir.
- **RSS:** RSS/Atom akışlarını takip edin (magnet ve .torrent ögeleri, Torznab boyutu ve magnet nitelikleri), ögelerine RSS görünümünde göz atın ve kurallarla (içerilecek/hariç tutulacak kelimeler veya regex, akış başına, kendi kaydetme klasörü, duraklatılmış başlama) yenilerini otomatik indirin. Her öge **Dosyaları seç** ile açılıp yalnızca bazı dosyaları indirilebilir. Hiç eş bulamayan ama web kaynağı (web seed) olan torrentler (Internet Archive torrentleri gibi) bir dakika sonra dosyalarını HTTP üzerinden indirmeye geçer.
- **Hız zamanlayıcısı:** tüm indirmeler ve torrentler için elle, seçilen saatler ve günlerde ya da haftalık planla açılan alternatif hız sınırları (durum çubuğundaki "kaplombağa" butonu).
- **Program çalıştırma:** bir indirme eklendiğinde ve tamamlandığında bir program çalıştırın (`{file}`, `{dir}`, `{name}`, `{url}`) ve her şey bittiğinde uykuya geçin, kapatın veya Multron'dan çıkın.
- **WebTorrent (varsayılan olarak kapalı):** `wss://` izleyicisi olan torrentler, web tarayıcısı kullanan kişilerle WebRTC üzerinden veri alışverişi yapabilir.
- **I2P (varsayılan olarak kapalı):** `.i2p` izleyicisi olan torrentler kendi I2P yönlendiriciniz (SAM köprüsü) üzerinden bağlanır ve karma modu açmadıkça normal interneti hiç kullanmaz.
- **SSL torrentleri:** yayıncısı sertifika dağıtan torrentler, *Seçenekler* sekmesinde eklediğiniz sertifikayla yalnızca TLS üzerinden bağlanır.
- **Gizlilik:** tüm eş bağlantıları için SOCKS5 vekil sunucusu (UDP izleyicileri, DHT, LSD ve UPnP kendi adresinizi göstereceği için bu sırada kapalı kalır; bu kapatılabilir), arabirim bağlama, IP filtreleri ve DHT / LSD / izleyicileri devre dışı bırakma.
- **IP filtreleri:** engelleme listesi veya izin listesi modu, bir dosyadan veya URL'den otomatik yükleme (eMule DAT, PeerGuardian P2P, CIDR; düz metin, gzip veya zip), ayrı IPv6 listesi, elle aralıklar, otomatik yenileme periyodu, *Şimdi Yükle*.

</details>

### SHA-256 doğrulaması

*Ayarlar → Bütünlük → Her indirmeden önce bir SHA-256 iste* seçeneğini etkinleştirin:

- Yeni Görev penceresi her dosya için beklenen SHA-256 karmasını sorar (tarayıcıdan gönderilen indirmeler de pencereyi açar).
- Multron Download Manager ayrıca indirmenin yanında `<dosya>.sha256`, `<dosya>.sha256sum`, `SHA256SUMS` ve `checksums.txt` dosyalarını arar ve karmayı otomatik olarak doldurur.
- İndirme bittiğinde dosya karması alınır ve karşılaştırılır. Bir uyuşmazlık indirmeyi her iki karma gösterilerek **başarısız** olarak işaretler; bir eşleşme yeşil bir **SHA-256** rozeti gösterir.
- Ayrıca daha sonra indirmenin **Bütünlük** sekmesinden beklenen karmayı ekleyebilir veya değiştirebilir ve yeniden doğrulayabilirsiniz.

### Ayarlara genel bakış

<details>
<summary><b>Tüm ayar bölümleri</b></summary>

Seçenekler penceresi, sol tarafta aranabilir bir ağaç yapısıyla klasik bir torrent istemcisi gibi düzenlenmiştir:

| Bölüm | Ayarlayabileceğleriniz |
| --- | --- |
| Görünüm | Tema (sistem / koyu / açık), vurgu rengi, saydamlık efektleri, malzeme ve yoğunluk, her tema için parlaklık — canlı önizlemeli |
| Görüntü | Sisteminiz ve çizim motoru, çizim kalitesi (Otomatik, Tam, Dengeli, Hafif ya da her efekt ayrı ayrı), akıcılık testi ve çizim motoru seçenekleri: Linux'ta DMABUF çizici, hızlandırılmış birleştirme, görüntü sunucusu ve NVIDIA titreme düzeltmesi; Windows'ta donanım hızlandırma, GPU ile pikselleştirme ve yumuşak kaydırma |
| Başlangıç ve Kapatma | Sistemle birlikte başlat (ifadeler Windows / macOS / Linux'u takip eder), simge durumunda başlat, tepside çalışmaya devam et, başlangıçta devam et, güncelleme kontrolü, bildirimler |
| Klavye kısayolları | Her işlemin tuşları, birini ya da hepsini sıfırlama, kısayolları kapatma |
| Dil | Uygulama dili (37 dil veya sistem dili), dil dosyaları, yeniden yükleme |
| Dosyalar | Varsayılan klasör, kategori klasörlerine ayır |
| Bağlantı | İndirme başına bağlantı (varsayılan 8, 100'e kadar), otomatik bağlantı ekleme, yavaş bağlantıları yeniden kurma, sitenin tüm sunucularını kullanma, küçük dosyaların kuyruğu beklememesi, sunucu istisnaları, sıralı indirme, eşzamanlı indirmeler, yeniden denemeler, User-Agent |
| Proxy ve DNS | Sistem proxy'si, proxy yok ya da testli kendi HTTP / HTTPS / SOCKS4 / SOCKS5 proxy'niz, hız testli DNS sunucuları, indirmelerin çıkacağı ağ bağdaştırıcısı |
| Uzaktan kontrol | Telefondan veya başka bir bilgisayardan tarayıcıyla kontrol, parola, yerel ağ erişimi, yalnızca kendi ağınızdaki cihazlara yanıt verme, her adres için QR kodu |
| Aktarım | Genel hız sınırı, siz yokken tam hız, pildeyken indirmeleri duraklatma |
| Bütünlük | SHA-256 iste, denetim toprağı (checksum) dosyalarını otomatik algıla |
| Zamanlayıcı | Belirli saatler ya da haftalık plan (tam hız, yavaş, beklet), hazır planlar, zamanlayıcıyı dinlendirme, kaçırılan başlangıcı telafi etme, yavaş hız |
| Gizlilik | Gizlilik düzeyi, izleme kodları, sayfa adresi, dosyalardaki web adresi, bulanık adlar, geçmişin süresi, kapanışta silinenler, İzleri şimdi sil, uygulamanın kendiliğinden bağlandığı yerler, Tor |
| Tarayıcı Entegrasyonu | Köprü açık/kapalı, port, tarayıcı indirmelerini onayla, tam ekran videolarda indirme simgesi, kurulum asistanı, bağlı eklentiler |
| Medya (yt-dlp) | yt-dlp sürümü ve güncellemesi, FFmpeg kurulumu, Deno kurulumu, varsayılan kalite, varsayılan video biçimi (MP4, MKV, WebM, MOV, AVI, FLV), tarayıcıdan çerezler, meta veri/küçük resim gömme |
| Torrent | Dinleme portu, UPnP, uTP, DHT, LSD, eş sınırı (varsayılan 500) |
| İzleyiciler · Besleme ve Sınırlar · Gizlilik · IP Filtreleri | Bkz. [Torrentler](#torrentler) |
| Bileşenler | Torrent motorunu, medya motorunu, köprüyü, tarayıcıyı (scraper), UPnP, uTP, DHT, LSD ve IP filtresini açın veya kapatın |
| Multron Cloud | Kötü amaçlı yazılım taraması (test aşamasında): dosya türleri, torrentler ve arşivlerle otomatik tarama, neyin yükleneceği ve yükleme sınırları, karantina, tarama geçmişi, sıkıştırılmış yüklemeler, hatırlanan parmak izleri ve bağlantı sayısı |
| Güvenlik | Güvenlik düzeyi (Temel, Standart, Yüksek, Katı), SmartScreen / Gatekeeper işareti, uygulama kilidi, engellenen dosya türleri ve siteler, yalnızca TLS 1.3, indirilen programları çalıştırmadan önce sorma, eklenti onayı ve güvenilir eklentiler, TLS sertifika ilkesi, HTTPS → HTTP yönlendirme engelleme, saklanan çerezleri temizleme |
| Güncellemeler ve Hakkında | Uygulama ve tüm bileşenler: kurulu ve en yeni sürüm, durum, *Şimdi güncelle* ve her biri için *Otomatik güncelle* anahtarı; tarayıcı eklentisi ve IP filtre listesi |

</details>

## Geliştiriciler için

Rust ve Tauri 2 ile, Svelte 5 + Tailwind CSS 4 arayüzüyle yazılmıştır.

![Rust](https://img.shields.io/badge/Rust-2021-000000?style=flat-square&logo=rust&logoColor=white) ![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?style=flat-square&logo=tauri&logoColor=white) ![Svelte](https://img.shields.io/badge/Svelte-5-FF3E00?style=flat-square&logo=svelte&logoColor=white) ![Tailwind CSS](https://img.shields.io/badge/Tailwind_CSS-v4-06B6D4?style=flat-square&logo=tailwindcss&logoColor=white) [![Lisans](https://img.shields.io/badge/lisans-GPL--3.0-blue?style=flat-square)](#lisans)

### Kaynaktan derleme

#### Önkoşullar

| Araç | Notlar |
| --- | --- |
| [Rust](https://rustup.rs) (kararlı, 1.85+) | `rustup default stable` |
| [Node.js](https://nodejs.org) 20+ ve npm | |
| **Windows:** “C++ ile masaüstü geliştirme” içeren Visual Studio Build Tools, WebView2 (Windows 11'de önceden kuruludur) | |
| **Windows kurulum oluşturucu:** [Inno Setup 7](https://jrsoftware.org/isinfo.php) (Inno Setup 6 de çalışır) | `winget install -e --id JRSoftware.InnoSetup.7` |
| **macOS:** Xcode Command Line Tools | `xcode-select --install` |
| **Ubuntu 24.04 / Linux Mint 22 / Debian 13:** | `sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev patchelf libssl-dev build-essential file libfuse2t64` |
| **Fedora:** | `sudo dnf install webkit2gtk4.1-devel libappindicator-gtk3-devel librsvg2-devel openssl-devel patchelf` ve “C Development Tools and Libraries” grubu |

#### Geliştirme modunda çalıştırma

```bash
git clone https://github.com/Multron-Community/Multron-Download-Manager.git
cd Multron-Download-Manager
npm run setup      # Tauri CLI ve ön uç paketlerini kurar
npm run dev        # Sıcak yeniden yükleme (hot reload) ile Vite + Rust uygulamasını başlatır
```

Aynı bilgisayarda çalışan bir tarama sunucusuna karşı Multron Cloud taramasını denemek için, uygulamayı başlatmadan önce `MULTRON_CLOUD_SERVER` değişkenini ayarlayın (örneğin `ws://127.0.0.1:5306/ws`). Yalnızca bu bilgisayardaki adresler kabul edilir; başka herhangi bir şey `wss://[api.viruskov.com/ws](https://api.viruskov.com/ws)` adresini kullanır.

#### Kurulum dosyalarını derleme

| Komut | Çıktı (`src-tauri/target/release/bundle/` veya `dist/` içinde) |
| --- | --- |
| `npm run build:windows` | Windows Inno Setup kurulum dosyası ve `dist/` içinde taşınabilir zip (`-x64-portable.zip`) |
| `npm run build:msix` | `dist/` içinde Microsoft Store paketi (`-x64.msix`). İmzasızdır: Store imzalar, Windows doğrudan kurmaz |
| `npm run build:mac` | `.app` ve `.dmg` |
| `npm run build:linux` | `.deb` (apt), `.rpm` (dnf, zypper) ve `.AppImage` |
| `npm run package:extension` | `dist/multron-browser-extension-chromium-v<sürüm>.zip` ve `-firefox-` (Firefox `background.scripts` içeren kendi bildirim dosyasını alır), ayrıca Chrome Web Store ve Microsoft Edge Eklentileri için `dist/store/multron-browser-extension-chrome-web-store-v<sürüm>.zip` (mağazaların kabul etmediği `key` alanı olmayan aynı derleme) |

Derlemeler her platformda hız için ayarlanmıştır:

- **Release derlemeleri** her CPU çekirdeğini kullanır (`codegen-units = 16`, thin LTO). Windows çok iş parçacıklı `rust-lld` ile bağlanır (`src-tauri/.cargo/config.toml`); Linux x86_64, Rust 1.90+ ile varsayılan olarak `rust-lld` kullanır ve Linux arm64 release işi `lld` kullanır; macOS, Apple'ın hızlı bağlayıcısını kullanır. Bir kod değişikliğinden sonraki release derlemesi modern bir masaüstü işlemcisinde yaklaşık bir dakika sürer.
- **Dev ve test derlemeleri** bağımlılıklar için hata ayıklama bilgilerini atlar ve yalnızca Multron Download Manager'ın kendisi için satır tablolarını tutar, böylece `cargo test` birkaç saniye içinde yeniden derlenir ve `target` klasörü çok daha küçük kalır.
- **CI** Rust derlemelerini önbelleğe alır (başarısız bir çalıştırmadan sonra da), aynı daldaki eski çalıştırmaları iptal eder ve Windows kurulum dosyası için sabit sürümlü Inno Setup 7’yi (GitHub sürümünden, yayıncı imzasını kontrol ettikten sonra) kurar.

Diğer yararlı komutlar: `npm test` (Rust birim testleri), `npm run check` (clippy, svelte-check ve çeviri, arayüz çağrısı ve tip denetimleri), `npm run test:ui` (tüm dillerde arayüz duman testi), `npm run test:extension` ve `npm run test:extension:firefox` (Chrome ya da Firefox'ta tarayıcı eklentisi testi), `npm run test:sandbox -- --snap` ya da `-- --flatpak` (Snap ya da Flatpak kurulumuyla eklenti, yalnızca Linux; bkz. [Sürüm yayınlama](#sürüm-yayınlama)), `npm run icons` (`src-tauri/icons/app-icon.png` dosyasından simgeleri yeniden üretme).

Bir sürümün Linux paketlerini yayın iş akışının yaptığı gibi Docker olan herhangi bir makinede denemek için: `sh scripts/docker-package-tests.sh [v<sürüm>]`. .deb, .rpm ve AppImage paketlerini Ubuntu, Debian, Fedora, openSUSE, Arch, CachyOS, Manjaro ve Gentoo üzerinde, GNOME, KDE Plasma, Cinnamon, MATE, Xfce ve LXQt içinde kurup başlatır; indirilen dağıtım paketlerini Docker birimlerinde tuttuğu için sonraki çalıştırmalar daha hızlıdır. `--only <ad,…>` denetimlerin bir kısmını çalıştırır; kayıtlar `~/multron-package-tests/logs` içindedir.

**Linux dağıtımları için derleme.** Her sürümde `multron-download-manager-<sürüm>-source.tar.xz` bulunur (`node scripts/source-tarball.mjs` ile üretilir): tüm Rust bağımlılıkları içinde ve arayüz ile eklenti önceden derlenmiş kaynak kod; internet olmadan derlenir. İki Cargo özelliği dağıtımlar içindir; resmî indirmeler `distro` olmadan ve `rar` ile derlenir:

- `distro` (yalnızca Linux) — yt-dlp, FFmpeg ve Deno'yu asla indirmez; sistem paketlerindekiler kullanılır, biri eksikse *Ayarlar → Medya* kurulacak paketi gösterir. Uygulama kendini de güncellemez; güncellemeyi paket yöneticisi yapar.
- `rar` (varsayılan olarak açık) — lisansı özgür yazılım lisansı olmayan UnRAR koduyla RAR açma. Yalnızca özgür yazılımdan oluşan bir derleme için kapatın.

```sh
cd multron-download-manager-<sürüm>/src-tauri
cargo build --release --offline --locked --features distro,tauri/custom-protocol                        # RAR ile
cargo build --release --offline --locked --no-default-features --features distro,tauri/custom-protocol  # RAR olmadan
```

Program `target/release/multron-download-manager` dosyasıdır. `/usr/bin/multron-download-manager` olarak, `packaging/flathub/` içindeki `.desktop` dosyası, simge ve metainfo ile birlikte kurun; verilerini `/usr/lib/Multron Download Manager/` klasörüne koyun (klasör adı uygulamanın ürün adıdır; bkz. `src-tauri/tauri.conf.json` → `bundle.resources`):

- `lang/` → `/usr/lib/Multron Download Manager/lang/`
- `extension/` → `/usr/lib/Multron Download Manager/browser-extension/`
- `extension-build/firefox/` → `/usr/lib/Multron Download Manager/browser-extension-firefox/`

`distro` derlemesi medya indirmeleri için dağıtımın `yt-dlp` ve `ffmpeg` paketlerine ihtiyaç duyar (bunları önerilen veya zorunlu bağımlılık yapın); `deno` isteğe bağlıdır ve YouTube indirmelerini hızlandırır.

### Sürüm yayınlama

<details>
<summary><b>Yayın iş akışı, Snap ve Flatpak ve güncelleme imzalama</b></summary>

Sürüm numaraları her bir parçayı 10'a kadar sayar ve bundan sonraki sürüm devreder:

```text
0.0.1 → 0.0.2 → … → 0.0.10 → 0.1.0 → … → 0.1.10 → 0.2.0 → … → 0.10.10 → 1.0.0 → 1.0.1 …
```

1. Değişikliklerinizi commit edin. Sürüm notlarını `release-notes/v<sürüm>.md` içinde yazın (isteğe bağlı) — iş akışı bunları GitHub sürümünün en üstüne, indirme tablosunun üzerine koyar. Bu dosya olmadan notları önceki sürümden bu yana yapılan commit'lerden ve pull request'lerden üretir. İş akışını yeniden çalıştırmak, hala taslak olan bir sürümün notlarını yeniler. `npm run release -- --dry-run` sıradaki sürümü yazdırır.
   - **Sürüm öncesi kontrol:** `python scripts/prerelease-check.py`, etiketten önce tüm sürüm numaralarının, sürüm notlarının, AppStream ve PAD dosyalarının, üçüncü taraf bildirimlerinin, çevirilerin, eklentinin ve imza anahtarlarının hazır olduğunu ve gizli anahtar, hata ayıklama kalıntısı ya da yorum satırı kalmadığını denetler; `--full` ayrıca biçimlendirme, clippy, testler, cargo deny, svelte-check, npm audit ve derlemeleri çalıştırır, `--online` GitHub'a etiketi, `main` üzerindeki iş akışlarını, son sürümü ve açık hataları sorar, `--fix-notices` ise `THIRD-PARTY-NOTICES.md` tablolarını yeniden yazar.
   - **Sürüm ve tarih:** `python scripts/set-release.py [<sürüm>|patch|minor|major|--next]` sürümü ve bugünün sürüm tarihini bunları taşıyan her dosyada ayarlar (`--sync-metainfo` sürüm notlarının özetini AppStream dosyalarına kopyalar).
   - **Yapay zekâ ile sürüm notları:** `python scripts/release-notes-ai.py` son etiketten bu yana yapılan değişikliklerden `release-notes/v<sürüm>.md` dosyasını GitHub Copilot CLI'a (ya da `--engine opencode` ile opencode'a) yazdırır veya günceller.
   - **GitHub'da:** Aynı işler GitHub'da da çalışır: her push ve pull request sürüm öncesi kontrolü uyarı olarak çalıştırır, kontrol başarısız olursa yayın iş akışı derlemeye geçmeden durur, elle başlatılan **Prepare release** iş akışı ise sürümü ve tarihi ayarlar, notları Copilot'a yazdırır (Copilot Requests izni olan fine-grained bir token ile `COPILOT_GITHUB_TOKEN` gizli anahtarı gerekir), `THIRD-PARTY-NOTICES.md` dosyasını yeniler ve kontrolün sonucuyla bir pull request açar.
2. `npm run release` — yukarıdaki kurala göre bir sonraki sürümü seçer (ilk sürüm `0.0.1`dir), `package.json`, `frontend/package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` ve `extension/manifest.json` içinde ayarlar, commit eder ve **yerel olarak** `v<sürüm>` etiketini oluşturur (hiçbir şey push edilmez). `npm run release -- 0.2.0` bunun yerine belirli bir sürümü yayınlar.
3. Hazır olduğunuzda push edin: `git push origin HEAD --follow-tags`.
4. **Release** iş akışı, `main` dalına yapılan bir push `src-tauri/tauri.conf.json` dosyasını ya da `release-notes/` içindeki bir dosyayı değiştirdiğinde (diğer push işlemleri derleme başlatmaz) ve her `v*` etiketinde çalışır. Bu dosyadaki sürüm henüz yayınlanmamışsa derler ve yayınlar, aksi takdirde sürümü yükseltmek için bir bildirimle hemen durur. Dolayısıyla sürümü yükselten bir commit push etmek yeterlidir, etiket isteğe bağlıdır. İmzalama işi `release-signing` ortamının onayını bekler (çalışma sayfasında **Review deployments → Approve and deploy**). Sürümü oluşturmak ve yayınlamak, tanımlıysa **`RELEASE_TOKEN`** gizli anahtarını kullanır (bu depoda *Contents* ve *Workflows* okuma ve yazma izni olan ince ayarlı bir token); çünkü yerleşik token, `.github/workflows` içindeki dosyaları değiştiren bir commit için sürüm oluşturamayabilir. **Actions → Release → Run workflow** mevcut sürümü elle derler: *draft* sürümü taslak olarak tutar, *pre-release* En Son (Latest) olarak işaretlemeden yayınlar.
   - **Derlenenler:** İş akışı her şeyi paralel olarak derler ve **tek bir** GitHub sürümüne ekler: Windows Inno Setup kurulum dosyası ve taşınabilir zip, imzasız Microsoft Store paketi (`.msix`, yalnızca Store gönderimi için), macOS DMG'leri (Apple Silicon + Intel), Ubuntu 24.04 üzerinde derlenen Linux `.deb` ve Ubuntu 22.04 üzerinde derlenen `.AppImage` artı Debian 12 (`.deb`), Fedora 43 ve openSUSE Leap 16 (`.rpm`) üzerinde derlenen yerel paketler, tümü x86_64 + arm64 için, tarayıcı eklentisi zip dosyaları, Mozilla imzalı Firefox `.xpi` dosyası, `SHA256SUMS.txt` ve imzalı `update.json`, ardından sürümü yayınlar.
   - **Firefox `.xpi`:** `.xpi` o sürüm addons.mozilla.org’da zaten varsa oradan indirilir; yoksa **`AMO_JWT_ISSUER`** ve **`AMO_JWT_SECRET`** gizli anahtarları tanımlıysa (addons.mozilla.org → Developer Hub → Manage API Keys) iş akışı sürümü Mozilla Eklentileri’ne gönderir ve imzalanması için en fazla 20 dakika bekler. İkisi de yoksa sürüm `.xpi` olmadan yayınlanır.
   - **Firefox add-on sync** iş akışı (`.github/workflows/amo-sync.yml`) bunu sonradan tamamlar: her sürümden sonra, 6 saatte bir ve elle çalıştırıldığında addons.mozilla.org'u kontrol eder, AMO'da henüz yoksa ve eklenti AMO'daki güncel sürümden bu yana değiştiyse son sürümün eklenti sürümünü gönderir (yalnızca sürüm numarasını artıran bir sürüm hiçbir şey göndermez ve onun yerine AMO'daki güncel imzalı `.xpi` dosyasını alır; her sürüm bir kez gönderilir: başarısız bir yükleme 6 saatlik çalışmalarda yeniden denenmez, iş akışını elle çalıştırmak yeniden gönderir ve **force** seçeneği değişmemiş eklentiyi de gönderir) ve Mozilla onayladığında imzalı `.xpi` dosyasını sürüme ekler.
   - **Chrome Web Store sync** iş akışı (`.github/workflows/cws-sync.yml`) aynısını [Chrome Web Mağazası](https://chromewebstore.google.com/detail/hgkcmkfmkomikbfpgihbmilcbmbejlme) için yapar: eklenti mağazadaki sürümden bu yana değiştiyse sürümün mağaza paketini yükler ve Google incelemesine gönderir; Chrome kurulu kopyaları sonra kendiliğinden günceller. İki gizli anahtar ister: **`CWS_SERVICE_ACCOUNT`**, bir Google Cloud hizmet hesabının JSON anahtarı (Chrome Web Store API'nin etkin olduğu bir projede oluşturun ve e-postasını Chrome Web Store Developer Dashboard'da **Account** bölümüne ekleyin) ve **`CWS_PUBLISHER_ID`**, panelde **Publisher → Settings** altındaki yayıncı kimliği. Bunlar yoksa iş akışı yalnızca bir uyarı gösterir.
   - **Edge Add-ons sync** iş akışı (`.github/workflows/edge-sync.yml`, betik `scripts/edge-sync.mjs`) aynı mağaza paketiyle aynısını Microsoft Edge Eklentileri için yapar: Edge Eklentileri'ndeki sürümü herkese açık ürün sayfasından okur (mağaza kimliği `0RDCKFP9H480`), eklenti o sürümden bu yana değiştiyse paketi Edge Add-ons API ile yükler ve Microsoft incelemesine gönderir. Başka bir gönderim hâlâ incelemedeyse sonraki çalıştırmayı bekler. İlk sürüm Partner Center'dan yayınlanana kadar hiçbir şey yapmaz. Partner Center → **Microsoft Edge** → **Publish API** (**Create API credentials**) sayfasından iki gizli anahtar ister: **`EDGE_CLIENT_ID`** ve **`EDGE_API_KEY`**. API anahtarlarının süresi dolar; anahtarı aynı sayfada yenileyip gizli anahtarı güncelleyin. Bunlar yoksa iş akışı yalnızca bir uyarı gösterir.
   - **Microsoft Store sync** iş akışı (`.github/workflows/msstore-sync.yml`, betik `scripts/msstore-sync.mjs`) her sürümden sonra uygulamayı Microsoft Store'da günceller. Sürümdeki `.msix` dosyasını alır, `SHA256SUMS.txt` ile karşılaştırır, son gönderimin paketini değiştirir, "Yenilikler" bölümünü sürüm notlarından doldurur ve Microsoft incelemesine gönderir; fiyat, metinler ve görseller olduğu gibi kalır. Başka bir gönderim incelemedeyse sonraki çalıştırmayı bekler ve sizin başlattığınız bir gönderimi asla silmez. Üç gizli anahtar ister: **`MSSTORE_TENANT_ID`**, **`MSSTORE_CLIENT_ID`** ve **`MSSTORE_CLIENT_SECRET`**. Bunlar için [Partner Center](https://partner.microsoft.com/dashboard) içinde **Account settings** bölümünü açın, **Tenants** altında bir Microsoft Entra ID kiracısı bağlayın ya da oluşturun (yenisini oluştururken Microsoft ödeme bilgisi içeren bir fatura hesabı isteyebilir), **User management** altında **Manager** rolüyle bir Microsoft Entra uygulaması ekleyin, uygulamayı açıp **Add new key** deyin. Anahtarların süresi dolar; aynı yerde yenisini oluşturup gizli anahtarı güncelleyin. Bunlar yoksa iş akışı yalnızca paketi elle yüklemeniz gerektiğini hatırlatır.
   - **SourceForge sync** iş akışı (`.github/workflows/sourceforge-sync.yml`) her sürümden sonra, Firefox add-on sync bittikten sonra ve elle çalıştırıldığında, SourceForge'da henüz olmayan sürüm dosyalarını [sourceforge.net/projects/multron-download-manager](https://sourceforge.net/projects/multron-download-manager/files/) üzerinde etiket adını taşıyan klasöre kopyalar. **`SF_USERNAME`** ve **`SF_SSH_KEY`** gizli anahtarlarını ister (SourceForge kullanıcı adı ve açık anahtarı Account Settings → SSH Settings altına eklenmiş özel bir SSH anahtarı); **`SF_API_KEY`** (Account Settings → Release API) tanımlıysa kurulum dosyalarını "Download Latest Version" dosyaları olarak da ayarlar. SourceForge'un SSH sunucusu bağlantıyı girişten önce kapatırsa çalışma hata yerine uyarıyla biter ve bir sonraki eşitleme yeniden dener.
   - **Retry after network errors** iş akışı (`.github/workflows/release-retry.yml`), bir Release, App tests, CI, Speed tests veya Security scan çalıştırması başarısız olduğunda ya da iptal edildiğinde çalışır (pull request çalıştırmalarına dokunmaz). GitHub işlerin bazılarına makine bulamadıysa (örneğin macOS makineleri doluyken *"The job was not acquired by Runner"*) ya da bir adım, günlüğünde görünen geçici bir ağ hatasıyla düştüyse (bir imaj deposunun *toomanyrequests*, *rate exceeded* veya *data limit exceeded* yanıtı, HTTP 429/502/503/504, kopan bağlantı ya da başarısız DNS sorgusu), bekler ve yalnızca başarısız işleri yeniden çalıştırır; en fazla 5 kez. Bekleme 5 dakikadan 2 saate kadar uzar; böylece boş macOS makinesi bulunmayan bir gecede bütün denemeler tükenmez. Elle iptal edilen çalıştırmaya, yerine aynı iş akışının daha yeni bir çalıştırması gelmiş olana ve başka bir sebeple düşen işe dokunmaz. Paket testleri de kapsayıcı imajlarını `scripts/pull-image.sh` ile çeker; bu betik 5 kez dener ve `public.ecr.aws` çalışmazsa aynı imajın `mirror.gcr.io` ve Docker Hub kopyalarına geçer. Her imaj o haftanın sonuna kadar GitHub Actions önbelleğinde tutulur; aynı haftadaki sonraki çalıştırmalar imajı yeniden indirmek yerine önbellekten yükler.
   - **Download badges** iş akışı (`.github/workflows/download-badges.yml`) GitHub ve SourceForge indirmelerini 6 saatte bir, her sürümden ve SourceForge sync'ten sonra ve elle çalıştırıldığında sayar (`scripts/download-counts.mjs`; güncelleme kontrolleri ve sağlama dosyaları sayılmaz) ve en üstteki indirme rozetlerinin okuduğu dosyaları `badges` dalında yayınlar.
   - **macOS imzası:** **`APPLE_CERTIFICATE`** (base64 `.p12` olarak Developer ID Application sertifikası), **`APPLE_CERTIFICATE_PASSWORD`** ve **`APPLE_SIGNING_IDENTITY`** gizli anahtarlarıyla uygulama bu sertifikayla imzalanır; **`APPLE_ID`**, **`APPLE_PASSWORD`** (uygulamaya özel parola) ve **`APPLE_TEAM_ID`** ile Apple ayrıca noter onayı verir ve macOS uygulamayı uyarısız açar. Bunlar yoksa uygulama ad-hoc imzalanır.
   - **PAD dosyası:** Yazılım indirme siteleri için PAD dosyası sürüme eklenmez: depodaki `multron-download-manager.xml` dosyasıdır (`https://raw.githubusercontent.com/Multron-Community/Multron-Download-Manager/main/multron-download-manager.xml`). `npm run build:windows` mevcut sürüm için bunu yeniden yazar (`node scripts/pad.mjs` `dist/` içindeki bir kurulum dosyasından aynısını yapar); sürüm değişikliği ile birlikte commit edin.

5. **Snap ve Flatpak**, sürüm yayınlandıktan sonra onun `.deb` paketlerinden x86_64 ve arm64 için derlenir (`.github/workflows/snap.yml` ve `.github/workflows/flatpak.yml`; ikisi de **Actions** altından herhangi bir sürüm için elle de çalıştırılabilir). Snap (`snap/snapcraft.yaml`), **`SNAPCRAFT_STORE_CREDENTIALS`** gizli anahtarı tanımlıysa Snap Store'un stable kanalında yayınlanır; tanımlı değilse yalnızca derlenir. Mağaza bir yüklemeyi elle incelemeye alırsa iş *Snap Store review* hatasıyla durur. Flatpak (`flatpak/io.github.Multron_Community.MultronDownloadManager.yml` ve yanındaki AppStream dosyası), `flatpak install --user <dosya>.flatpak` ile kurulabilen bir `.flatpak` paketi olarak derlenir. Ardından `.github/workflows/release-bundles.yml` iki mimarinin `.snap` ve `.flatpak` dosyalarını sürüme ekler ve `SHA256SUMS.txt` dosyasına yazar (snap ve Flatpak kendini güncellemediği için imzalı `update.json` içinde yer almazlar). Sonradan eklemek için **Actions** altında **Attach Snap and Flatpak** iş akışını sürüm numarası ve onları derleyen Release çalıştırmasının kimliğiyle çalıştırın. Flathub uygulamaları kendisi derlediği için orada yayınlamak, bu manifesti bir kez [flathub/flathub](https://github.com/flathub/flathub) deposuna göndermek demektir; yerel `app.deb` kaynağı her mimari için sürümün `.deb` adresi ve SHA-256 değeriyle değiştirilir. Gönderime hazır bu kopya `packaging/flathub/` klasöründedir: her kararlı sürümden sonra iş akışı onu yeni `.deb` dosyalarına (adres ve SHA-256) ve sürüm listesine yönlendirir ve `main` dalına commit eder (`node scripts/flathub-update.mjs <sürüm>` aynısını elle yapar). Snap için böyle bir dosya gerekmez: sürümünü derlendiği sürümden alır. Snap veya Flatpak içinde Multron Download Manager kendini güncellemez (bunu mağaza yapar), tarayıcı eklentisini tarayıcının görebileceği bir klasörden yükler ve kendisini `flatpak run` ya da `/snap/bin` üzerinden başlatan bir native messaging yardımcısı kaydeder. **AUR sync** iş akışı (`.github/workflows/aur-sync.yml`) her sürümden sonra `multron-download-manager-bin` paketini Arch User Repository'de yayınlar: sürüm numarasını ve sağlama değerlerini `packaging/aur/PKGBUILD` dosyasına yazar (`.deb` sağlama değerleri `SHA256SUMS.txt` ile aynı olmalıdır), paketi denetim için bir kez derler ve `PKGBUILD` ile `.SRCINFO` dosyalarını **`AUR_SSH_KEY`** gizli anahtarıyla (açık anahtarı aur.archlinux.org hesabında olan özel anahtar) gönderir. pacman ile kurulan kopya, snap ve Flatpak gibi güncellemeleri pacman'a veya AUR yardımcısına bırakır.

Kurulu kopyalar otomatik güncellemeler aracılığıyla yeni sürümü alır: her biri kendi platformu ve paket biçimi için dosyayı indirir ve yalnızca imzalı `update.json` ve dosyanın SHA-256 karması doğrulandığında kurar. Yayınlandıktan sonra iş akışı, her dosya için SHA-256 karmasıyla bulunan bir VirusTotal bağlantısı içeren bir tabloyu sürüm notlarına ekler.

**Güncelleme imzalama (bir defalık kurulum).** Sürümler, açık yarısı uygulamaya gömülü olan bir Ed25519 anahtarı (`src-tauri/update-key.pub`) ile imzalanır. Release iş akışı bu dosya boşken çalışmayı reddeder.

1. `node scripts/update-keys.mjs` komutunu çalıştırın. Açık anahtarı `src-tauri/update-key.pub` dosyasına ve özel anahtarı `~/multron-update-signing-key.txt` dosyasına (asla deponun içine değil) yazar. Açık anahtarı commit edin.
2. GitHub'da *Settings → Environments* sayfasını açın, **`release-signing`** ortamını oluşturun, kendinizi **gerekli inceleyen (required reviewer)** olarak ekleyin ve bunu `main` dalı ile `v*` etiketleriyle sınırlayın.
3. Özel anahtarı ortam gizli anahtarı (secret) olarak **`UPDATE_SIGNING_KEY`** adıyla ekleyin, çevrimdışı bir yedeğini tutun ve dosyayı bilgisayarınızdan silin.

Her sürüm ardından imzalama işi anahtarı okumadan önce onayınızı bekler. Anahtarı güvende tutun: kurulu kopyalar yalnızca onunla imzalanmış güncellemeleri kabul eder, dolayısıyla yeni bir anahtar (`--rotate`) her kullanıcının bir sonraki sürümü bir kez elle kurması gerektiği anlamına gelir.

**CI** iş akışı, her push ve pull request için Windows, macOS ve Linux üzerinde svelte-check, ön uç derlemesi, `cargo fmt`, clippy ve Rust testlerini, ayrıca bulguları orada uyarı olarak görünen sürüm öncesi kontrolü çalıştırır. Bunlara bir arayüz duman testi (`npm run test:ui`) da eklenir: gerçek arayüz, sahte bir arka uca bağlı olarak başsız Chrome'da açılır ve tüm dillerde her görünümü, iletişim kutusunu ve ayar bölümünü dolaşır. Herhangi bir betik hatası, konsol hatası ya da yanıt vermeyi bırakan bir sayfa işi başarısız yapar. İki denetim daha parçalar arasındaki bağlantıları korur: `npm run check:commands`, arayüzün yaptığı her çağrıyı ulaştığı Rust komutuyla karşılaştırır (ad, argüman adları ve boş gelebilecek argümanlar); `npm run test:extension` ise tarayıcı eklentisini sahte bir uygulamanın yanında başsız Chrome'a yükler, dosya ve magnet bağlantılarına tıklar, tarayıcının bir indirme başlatmasına izin verir, *Hepsini indir…* düğmesini kullanır ve açılır pencereyi açar. Kaydettiği istekler `scripts/extension-requests.json` dosyasında tutulur ve bir Rust testi uygulamanın içlerindeki her alanı okuduğunu denetler. `npm run test:extension:firefox` aynısını WebDriver BiDi üzerinden başsız Firefox'ta yapar; `npm run check:types` ise arayüzün bir Rust komutundan okuduğu ya da ona gönderdiği her değeri Rust tipiyle karşılaştırır (alan adları, isteğe bağlı ve boş alanlar, enum değerleri). Sürüm yükseltmeleri bir Rust testiyle korunur: `src-tauri/tests/fixtures/saved-data/` içinde tutulan her eski sürümün kayıtlı verisini (ayarlar, indirmeler, geçmiş, karantina, RSS beslemeleri ve kimi bitmiş, kimi yarıda duraklatılmış torrentler) açar ve bir şey kaybolur ya da sıfırlanırsa başarısız olur; `scripts/set-release.py` her yeni sürümün anlık görüntüsünü ekler ve görüntü yoksa sürüm durur. Tarayıcıları, npm'i ve imaj depolarını her push'ta yormamak için CI önce commit'i dalda CI'dan son geçen commit'le (pull request'te tabanıyla) karşılaştırır: eklenti testleri, Mozilla eklenti denetleyicisi ve AppImage kurucusunun Python 3.6 ve 3.14 testi yalnızca kendi dosyaları ya da `ci.yml` değiştiyse çalışır; karşılaştırma yapılamazsa hepsi çalışır. Arayüz, Görüntü kodu, Snap ya da Flatpak manifesti veya testin kendisi değiştiğinde `scripts/webkit-lag-test.py`, 80 örnek indirmenin her çizim kalitesiyle ne kadar akıcı kaydığını Ubuntu'nun WebKitGTK'sında, Snap'in çalışma ortamında, Flatpak manifestinde adı geçen çalışma ortamında, Windows'ta WebView2'nin motoru olan Edge'de ve macOS'ta WKWebView'da ölçer. Uzun, kısa ve boş listede sol panelin fareyi ne kadar hızlı izlediğini de ölçer; `scripts/desktop-lag-test.sh` bunu konteynerlerde GNOME, KDE, Sway, labwc, Xfce, Cinnamon ve MATE içinde tekrarlar. Bir pencere açılmazsa ya da Otomatik, Dengeli veya Hafif saniyede 24 kareden yavaş ya da Tam'dan %15'ten fazla yavaşsa başarısız olur; Linux'ta sanal bir 4K ekrandaki ikinci ölçüm de, imleç kenar çubuğu ve liste üzerinde gezerken Otomatik, Dengeli'den en az iki kat hızlı değilse başarısız olur. Başarısız bir ölçüm iş düşmeden önce bir kez daha yapılır ve sonuçlar işin özetinde görünür. Torrent kodu ya da kitaplıkları değiştiğinde `scripts/torrent-library-test.py`, `src-tauri/patches` içindeki değiştirilmiş üç kitaplığın testlerini Windows, macOS ve Linux'ta çalıştırır; `scripts/torrent-exchange-test.py` ise aynı makinedeki gerçek bir qBittorrent ile dosya alışverişi yapar: uygulama ondan indirir ve ona yükler; bunu TCP ve uTP üzerinden, şifreleme zorunluyken ve kapalıyken, yalnızca bir magnet bağlantısıyla da yapar ve her baytı denetler. Başsız bir Chrome da uygulamadan WebTorrent üzerinden bir torrent indirir. Linux'ta qBittorrent değişimini paket kaybeden, sırasını bozan ve tekrarlayan yavaş bir hatta bir kez daha yapar. Torrent listesini sıralayan ve süzen arayüz kodunun kendi birim testleri vardır (`npm run test:unit`).

Linux'ta `node scripts/sandbox-extension-test.mjs --snap` (ya da `--flatpak`) tarayıcı eklentisini kurulu Snap ya da Flatpak ile dener. Uygulamanın kendi ayarlarını kenara alır, uygulamayı boş bir portta kendi sandbox'ı içinde başlatır, uygulamayla gelen eklentiyle Firefox'tan (Chrome için `--browser chrome` ya da `both`) bir bağlantı ve bir tarayıcı indirmesi gönderir ve her dosyanın tarayıcının çerezleriyle bayt bayt doğru geldiğini denetler. Ardından uygulamayı kapatır ve eklentinin onu native messaging ile yeniden başlatabildiğini denetler. `--install store` ya da `--install <dosya>` önce paketi kurar; sonunda her şey eski yerine konur.

Hata ve güvenlik sorunu arayan başka denetimler de vardır:

- **CodeQL**, Rust, TypeScript ve iş akışı kodunu her push'ta ve her hafta tarar; bulgular Security sekmesinde görünür.
- **Güvenlik taraması** her push ve pull request'te ve haftada iki kez çalışır: Gitleaks tüm geçmişte parola ve anahtar arar, OSV-Scanner bütün bağımlılıklarda bilinen açıkları, Semgrep güvensiz kodu arar, OpenSSF Scorecard projeyi puanlar. Bilinen açığı olan bir bağımlılık ekleyen pull request durdurulur.
- **Saldırı testleri** (`node scripts/security-tests.mjs`) uygulamaya Windows ve Linux'ta saldırır: dosya adına gizlenmiş komutlar, ev ağına yönlendirmeler, tarayıcı köprüsüyle konuşan web sayfaları, klasörünün dışına yazan arşivler, parola denemeleri ve bitmeyen cevaplar.
- **Bozuk veri testleri** her değişiklikte birim testleriyle birlikte çalışır: binlerce bozuk izleyici cevabı, eş mesajı, `.torrent` dosyası, WebRTC teklifi, arşiv ve web sayfası uygulamayı asla çökertmemeli; hasarlı ayarlar, listeler ve torrent oturumları okunabilen her şeyi korumalıdır. Arayüz testi de pencereye yüzlerce rastgele güncelleme gönderir ve her listenin tam olarak verileni gösterdiğini denetler.
- **Fuzz testleri** her hafta çalışır ve güvenilmeyen veri okuyan ayrıştırıcılara rastgele veri verir: arşiv listeleri (ZIP, RAR, 7z, tar, ISO, UDF), `.torrent` dosyaları, izleyicilerden ve eşlerden gelen cevaplar, sunucudan gelen dosya adları, IP filtre listeleri, dil dosyaları, Click'n'Load verisi, RSS beslemeleri, web sayfaları ve yt-dlp ile FFmpeg indirmelerinin imzaları. Bir ayrıştırıcıyı çökerten girdi, iş akışı çıktısı olarak saklanır. Linux veya macOS'ta yerel olarak çalıştırmak için: `cargo install cargo-fuzz`, ardından `src-tauri` içinde `cargo +nightly fuzz run archive`.
- **Değişiklik (mutasyon) testleri** testlerin kendisini denetler: kodu bilerek değiştirir (bir `<` işareti `<=` olur, bir `&&` işareti `||` olur) ve testler bunu fark etmezse başarısız olur. `npm run check:mutations` bunu torrent listesi kodu için yapar; cargo-mutants da her hafta Rust'taki ayarlar, dosya adı, izleyici ve ek özellikler kodu için yapar.
- **Hız testleri** indirme veya torrent motoru değiştiğinde çalışır: yukarıdaki hız tablosunun satırları, yalnızca birkaç bağlantıya izin veren bir sunucu ve torrent motorunun hızlı bir hattaki ve paket kaybeden bir hattaki hızı; sonuçlar iş özetinde gösterilir.
- **İş akışı ve bağlantı denetimleri**, GitHub iş akışlarında zizmor'u, belgelerdeki bağlantılarda lychee'yi çalıştırır.

</details>

### Proje yapısı

<details>
<summary><b>Klasör yapısı</b></summary>

```text
Multron-Download-Manager/
├── src-tauri/                  # Rust uygulaması (Tauri v2)
│   ├── src/
│   │   ├── lib.rs, main.rs, starting.rs   # Açılış ve yükleme ekranında görünen adımlar
│   │   ├── commands/           # Pencerenin isteyebildiği her şey, konu başına bir dosya
│   │   ├── manager.rs, manager/    # Bütün indirmeler: ekleme, kuyruk, kontrol, çalışma, görünüm, zamanlama
│   │   │   └── automation/     # Sonrasında olanlar: arşiv açma, bulut taraması, akışlar, güç, sınırlar
│   │   ├── engine/             # HTTP motoru: yoklama, parçalar, yönlendirmeler, tekrar deneme, hız sınırı
│   │   ├── torrent.rs, torrent/    # BitTorrent: ayarlar, eşler, ilerleme, dosyalar, herkese açık izleyiciler
│   │   ├── media.rs, media/    # yt-dlp, FFmpeg ve Deno: kurulum, arama, boyutlar, dönüştürme
│   │   ├── cloudscan.rs, cloudscan/   # Multron Cloud: parmak izleri, bağlantı, yükleme, sonuçlar
│   │   ├── selfupdate.rs, selfupdate/  # Güncellemeler: imzalı liste, indirme, platforma göre kurulum
│   │   ├── unpack.rs, unpack/  # Arşivler: biçimler, parçalı arşivler, boyut sınırları
│   │   ├── settings.rs, settings/  # Ayarlar: varsayılanlar, düzeltmeler, kurallar
│   │   ├── resolver.rs, providers.rs   # Google Drive, MEGA, Dropbox, MediaFire, GitHub …
│   │   ├── bridge.rs, nativehost.rs    # Tarayıcı eklentisiyle bağlantı
│   │   └── */tests.rs          # Testler, denetledikleri kodun yanında
│   ├── patches/                # BitTorrent kitaplıklarının değiştirilmiş kopyaları
│   ├── cli/, http-helper/      # Uygulamayla gelen iki küçük program
│   ├── fuzz/                   # Bozuk veri (fuzz) testleri
│   └── tauri*.conf.json        # Pencere ve paket yapılandırması
├── frontend/                   # Svelte 5 + TypeScript + Tailwind CSS v4 arayüzü
│   ├── src/
│   │   ├── components/         # downloads/, torrents/, cloud/, views/, shell/, windows/
│   │   │   └── settings/       # Ayarlar: sayfa başına bir dosya, listesi pages.ts içinde
│   │   ├── lib/                # Uygulamaya çağrılar, durum, çeviri, temalar, biçimlendirme
│   │   ├── styles/             # Konularına göre stil dosyaları; sırası style.css içinde
│   │   └── types/              # Uygulama ile arayüzün paylaştığı veriler
│   └── tests/                  # Birim testleri
├── lang/                       # Dil dosyaları: en.ini, tr.ini, de.ini … (programın yanına kurulur)
├── extension/                  # Tarayıcı eklentisi (Manifest V3, Chrome + Firefox)
├── installer/, flatpak/, snap/ # Windows, Flathub ve Snap Store paketleri
├── release-notes/              # Her GitHub sürümünde gösterilen notlar (v<sürüm>.md)
├── scripts/                    # *-check: denetimler, *-test ve *-smoke: testler, build-* ve release: paketler
│   └── app-tests/              # Gerçek paketi kapsayıcıda çalıştıran testler
└── .github/workflows/          # CI, güvenlik ve sürüm iş akışları
```

</details>

## Çeviri yapma

Her dil, `lang` klasöründe bir `.ini` dosyasıdır — depoda `lang/`, kurulumdan sonra ise programın yanındaki `lang` klasörü (Windows'ta `C:\Program Files\Multron Download Manager\lang`, macOS ve Linux'ta programın kaynak klasörü). Satırlar İngilizce metinle anahtarlanır:

```ini
[language]
code=tr
name=Türkçe
english=Turkish

[strings]
Pause all=Tümünü duraklat
{count} peers={count} eş
status|Completed=Tamamlandı
0 \= no limit.=0 = sınır yok.
```

- Dil eklemek için `en.ini` dosyasını kopyalayın, kopyaya dil kodunu ad olarak verin (örneğin `pl.ini`), `code` ve `name` değerlerini ayarlayın ve her `=` işaretinden sonraki metni çevirin. Ayarlar → Dil sayfasında **Yeniden yükle**'ye basın (veya uygulamayı yeniden başlatın), dil listede görünür — yeniden derlemek gerekmez.
- `{name}` yer tutucuları uygulama tarafından doldurulur; bunları oldukları gibi tutun.
- `context|Text` anahtarları, İngilizce'de aynı olan ancak diğer dillerde farklı olan kelimeleri ayırır (bir indirmenin *Completed* durumu ile *Completed* listesi).
- İngilizce metnin içindeki `=` işareti `\=` olarak yazılır; `\n` satır sonudur. `;` ile başlayan satırlar yorumdur. Boş bir çeviri İngilizceye döner.
- Aynı dosyalar sistem tepsisi menüsünü, bildirimleri ve kategori klasör adlarını da çevirir.
- `npm run check:i18n` bir dil dosyasında eksik olan her dizeyi listeler (CI eksik dizelerde başarısız olur).
- `node scripts/add-language.mjs <kod>` yeni bir dili (örneğin `et`, `he`, `sw`) makineyle `lang/<kod>.ini` dosyasına çevirir, `--extension` tarayıcı eklentisini de ekler; `--update` yeni metin eklendikten sonra mevcut dillerde yalnızca eksik dizeleri doldurur. Dili biliyorsa DeepL, bilmiyorsa Azure Translator kullanılır; anahtarlar `DEEPL_API_KEY` veya `AZURE_TRANSLATOR_KEY` (+ `AZURE_TRANSLATOR_REGION`) ortam değişkenlerinden okunur. İkisinin de ücretsiz aylık hakkı vardır (DeepL 500.000 karakter, Azure 2.000.000); bir dil yaklaşık 70.000 karakterdir. Anahtar yoksa `--provider opencode`, kurulu bir [OpenCode](https://opencode.ai) üzerinden ücretsiz bir model kullanır (`--model` başka birini seçer); daha yavaştır, ama kısa ve belirsiz etiketler için eklenen notlar ona sıradan bir çevirmende olmayan bağlamı verir. Elle yapılan çeviriler asla üzerine yazılmaz. `--dry-run` önce boyutu gösterir.

## Sık sorulan sorular

<details>
<summary><b>Multron Download Manager ücretsiz mi?</b></summary>

Evet. Windows, macOS ve Linux için GPL-3.0-or-later lisansıyla yayınlanan ücretsiz ve açık kaynaklı bir yazılımdır. Bkz. [Lisans](#lisans).

</details>

<details>
<summary><b>Tarayıcı indirmeleri Multron Download Manager'a gelmiyor. Neye bakmalıyım?</b></summary>

Tarayıcı eklentisini kurun (bkz. [Tarayıcı eklentisi](#tarayıcı-eklentisi)). Eklenti uygulamayla `http://127.0.0.1:6801` üzerinden konuşur, uygulamada bir kez onaylanması gerekir ve uygulama kapalıyken onu başlatabilir. *Ayarlar → Tarayıcı Entegrasyonu* bağlı her eklentiyi listeler ve eklentiyi yeniden kurabilir. Eklenti açılır penceresinde *Şu dosya türlerini devralma* altında listelenen dosya türleri tarayıcıda kalır.

</details>

<details>
<summary><b>YouTube indirmeleri neden yavaş?</b></summary>

Deno olmadan YouTube indirmeleri yaklaşık 100 KB/s'ye yavaşlatır. Multron Download Manager, ilk YouTube videosunu indirdiğinizde Deno'yu kendisi kurar; *Ayarlar → Güncellemeler ve Hakkında* durumunu gösterir ve bir *Şimdi güncelle* düğmesi sunar.

</details>

<details>
<summary><b>macOS uygulamanın hasarlı olduğunu ya da açılamayacağını söylüyor.</b></summary>

macOS derlemeleri henüz Apple tarafından noter onaylı değil. Uygulamayı bir kez açın, ardından **Sistem Ayarları → Gizlilik ve Güvenlik** bölümüne gidip **Yine de Aç**'a tıklayın. macOS uygulamanın hasarlı olduğunu söylerse Terminal'de `xattr -cr "/Applications/Multron Download Manager.app"` komutunu çalıştırın.

</details>

<details>
<summary><b>Multron Cloud dosyalarımı yüklüyor mu?</b></summary>

Multron Cloud taraması test aşamasındadır. Önce yalnızca dosyaların SHA-256 parmak izlerini gönderir; yalnızca bulutun tanımadığı dosyalar, yükleme sınırına kadar yüklenir (otomatik taramalarda varsayılan 15 MB, *Kötü amaçlı yazılım tara* düğmesinde 100 MB). Tam yol gönderilmez. Sözleşme ilk taramadan önce sorulur ve reddetmek otomatik taramayı kapatır. Bkz. [Güvenlik ve gizlilik](#güvenlik-ve-gizlilik).

</details>

<details>
<summary><b>Multron Download Manager nasıl güncellenir?</b></summary>

Doğrudan indirilen sürümler kendini günceller: yeni bir sürüm, ancak imzalı `update.json` dosyası ve dosyanın SHA-256 değeri doğrulandıktan sonra kurulur (bkz. [Güncellemeler nasıl doğrulanır](#güncellemeler-nasıl-doğrulanır)). Microsoft Store, Snap, Flatpak ve AUR sürümlerini ise mağaza ya da paket yöneticisi günceller.

</details>

<details>
<summary><b>Kurmadan kullanabilir miyim?</b></summary>

Evet, Windows'ta: taşınabilir zip, USB bellek dahil her klasörden çalışır. Ayarlar ve indirme listesi yanındaki `data` klasöründe kalır ve bulunduğu yerde kendini günceller.

</details>

<details>
<summary><b>Nasıl yardımcı olabilirim?</b></summary>

Hataları ve fikirleri [issues](https://github.com/Multron-Community/Multron-Download-Manager/issues) bölümüne yazın, bir çeviriyi düzeltin (bkz. [Çeviri yapma](#çeviri-yapma)), bir pull request gönderin (bkz. [Katkıda bulunma](#katkıda-bulunma)), [Discord sunucusuna](https://discord.gg/xXmQw3MUAR) katılın ya da projeyi [Patreon](https://www.patreon.com/cw/multron) üzerinden destekleyin.

</details>

## Katkıda bulunma

Herkes katkıda bulunabilir: hata bildirimleri, fikirler, çeviriler ve kod. Depoyu fork edin, bir dalda çalışın ve `main` dalına bir pull request açın. İlk seferde [Katkıda Bulunan Lisans Sözleşmesi](CLA.md)'ni imzalamanız istenir; bu sözleşme Multron Community'nin katkınızı başka lisanslarla da yayınlayabilmesini sağlar. Başlamadan önce [CONTRIBUTING.md](CONTRIBUTING.md) dosyasına bakın.

## Sponsorlar

**Multron Download Manager** ücretsiz, açık kaynaklı ve reklamsızdır — abonelik, kilitli özellik veya paket halinde gelen ek yazılımlar yoktur. Sponsorluklar doğrudan sunucu masraflarını karşılar, **Multron Cloud** zararlı yazılım taramasını ayakta tutar ve Windows, macOS ile Linux sürümlerindeki geliştirmeleri hızlandırır.

<div align="center">
  <p>
    <a href="https://github.com/Betonf">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/sponsors/beto-dark-tr.svg" />
        <source media="(prefers-color-scheme: light)" srcset=".github/assets/sponsors/beto-light-tr.svg" />
        <img src=".github/assets/sponsors/beto-dark-tr.svg" alt="Beto Mattos — Kurucu Sponsor" width="640" />
      </picture>
    </a>
  </p>
  <p>
    <a href="https://www.patreon.com/cw/multron">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/sponsors/cta-dark-tr.svg" />
        <source media="(prefers-color-scheme: light)" srcset=".github/assets/sponsors/cta-light-tr.svg" />
        <img src=".github/assets/sponsors/cta-dark-tr.svg" alt="Patreon üzerinden sponsor ol" width="640" />
      </picture>
    </a>
  </p>
  <sub>Her sponsor kendi izniyle burada listelenir — Multron'un bağımsız kalmasına destek ol.</sub>
</div>

## Lisans

Multron Download Manager, [GNU Genel Kamu Lisansı v3.0 veya sonrası](LICENSE) (GPL-3.0-or-later) ile yayınlanan **ücretsiz ve açık kaynaklı bir yazılımdır**. Telif Hakkı © 2026 Multron Community.

- Her amaçla kullanabilir, kaynak kodu okuyup değiştirebilir ve kopyalarını, değiştirilmiş ya da değiştirilmemiş olarak paylaşabilir, hatta satabilirsiniz.
- Değiştirilmiş bir sürümü paylaşırsanız, kaynak koduyla birlikte yine GPL altında kalmalı ve farklı bir ad ile logo kullanmalıdır ([LICENSE-EXCEPTION.md](LICENSE-EXCEPTION.md)).
- RAR açma, kendi lisansı olan UnRAR kodunu kullanır; bunu GPL kodla birleştirmek için gereken ek izin [LICENSE-EXCEPTION.md](LICENSE-EXCEPTION.md) dosyasındadır.
- Uygulamanın kullanabildiği Multron Cloud kötü amaçlı yazılım taraması gibi çevrimiçi hizmetlerin kendi şartları vardır ve GPL kapsamında değildir.
- Üçüncü taraf bileşenler kendi lisanslarını korur — bkz. [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

---

<div align="center">

<img src=".github/assets/Multron_Download_Manager_logo.png" alt="" width="48" />

**Multron Download Manager** — Multron Community

[Discord](https://discord.gg/xXmQw3MUAR) · [Patreon](https://www.patreon.com/cw/multron) · [Hata bildir veya özellik iste](https://github.com/Multron-Community/Multron-Download-Manager/issues) · [Sürümler](https://github.com/Multron-Community/Multron-Download-Manager/releases)

</div>
