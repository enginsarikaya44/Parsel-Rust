<div align="center">

<img src="docs/media/logo.png" width="112" alt="Parsel simgesi">

# Parsel

**Masaüstünüz, düzenli.**

Windows 11 için sekmeli, cam görünümlü masaüstü düzenleyici.<br>
Rust ile yazıldı · tek dosya, ~1 MB · kurulum gerektirmez

[Tanıtım videosu](docs/media/parsel-tanitim.mp4) · [Yenilikler](CHANGELOG.md) · [Özellikler](#özellikler) · [İndir ve çalıştır](#i̇ndir-ve-çalıştır) · [Yapay zekâ ile kullanım](#yapay-zekânıza-yaptırın-parsel-cli) · [Derleme](#kaynaktan-derleme)

<br>

<img src="docs/media/parsel-tanitim.gif" width="760" alt="Parsel tanıtım animasyonu">

</div>

---

## Parsel nedir?

Masaüstündeki kısayollar, klasörler ve belgeler zamanla birikir. Parsel bunları **bölme** adı verilen yarı saydam, buzlu cam panellere toplar. Bölmeler duvar kağıdının hemen üstünde, pencerelerinizin altında durur.

İlk açılışta her şey türüne göre kendiliğinden yerine konur. Sonrasında bölmeleri dilediğiniz gibi taşıyabilir, birleştirip sekmeli hale getirebilir, başlığa toplayabilir ya da masaüstüne çift tıklayarak tamamen gizleyebilirsiniz.

<p align="center">
  <img src="docs/screenshots/ana-ekran.png" alt="Parsel ana ekran: solda Masaüstü, Programlar ve Klasörler bölmeleri, sağda sekmeli Belgeler bölmesi ve açılmış Bu hafta bölmesi">
</p>

### Neden Rust?

| | |
|---|---|
| 📦 **Tek dosya** | `parsel.exe` yaklaşık 1 MB'tır. Python, .NET ya da ek DLL gerektirmez; yalnızca Windows'un kendi bileşenlerini kullanır. |
| ⚡ **Yerel çizim** | Arayüz doğrudan Win32 + Direct2D + DirectWrite ile çizilir. Cam efekti Windows'un kendi akrilik katmanından gelir. |
| 🧊 **Arayüz donmaz** | Simgeler arka plan iş parçacıklarında yüklenir. Masaüstü kancaları ayrı bir iş parçacığında çalışır, sistemin faresini hiç bekletmez. |
| 🖥️ **Keskin görüntü** | Ekran başına DPI farkındalığı (PerMonitorV2) sayesinde farklı ölçekli ekranlarda bile bulanıklaşmaz. |

## 🎬 Tanıtım videosu

48 saniyelik videoda temel özellikler sırayla gösterilir:

1. Dağınık masaüstünün bölmelere yerleşmesi
2. Başlığa toplama
3. Sekmeli birleştirme
4. Çift tıklayarak gizleme
5. Temalar
6. Ayarlar penceresi
7. `parsel-cli` ile çalışan bir yapay zekâ ajanı

▶️ **[docs/media/parsel-tanitim.mp4](docs/media/parsel-tanitim.mp4)** (1920×1080, 30 fps)

> GitHub'da videonun README içinde oynaması için MP4 dosyasını bir issue ya da PR yorumuna sürükleyip bırakın. Oluşan `https://github.com/user-attachments/...` bağlantısını bu satırın yerine yapıştırın.

## Özellikler

### 📁 Klasör portalı <sup>yeni</sup>
Bir bölme masaüstü öğeleri yerine **herhangi bir klasörü canlı olarak** gösterebilir: İndirilenler, bir proje klasörü ya da bir ağ paylaşımı. Klasörde bir şey değişince bölme kendiliğinden güncellenir.
- Alt klasöre girmek için çift tıklayın, geri çıkmak için başlıktaki **‹** düğmesine ya da `Backspace` tuşuna basın. Başlık bulunduğunuz yolu gösterir: `Projeler › 2026 › Tasarım`.
- Portala sürüklenen dosyalar o klasöre taşınır (farklı sürücüdeyse kopyalanır). İşlem Gezgin'deki gibi `Ctrl`+`Z` ile geri alınabilir.
- Oluşturmak için sağ tık → *Yeni klasör portalı…* seçin ya da var olan bir sekmeyi *Bu sekmeyi klasör portalı yap…* ile dönüştürün.

### 🔎 Bölme içinde arama <sup>yeni</sup>
Bir bölmeye tıklayıp yazmaya başlayın. Başlık bir arama kutusuna dönüşür ve öğeler anında süzülür. `Enter` ilk eşleşmeyi açar, `Esc` aramayı kapatır, `Ctrl`+`F` arama kutusunu açar. Klasör portallarında da çalışır.

### 🖥️ Ekran düzenine göre otomatik yerleşim <sup>yeni</sup>
Dizüstünü harici monitöre bağlayıp ayırdığınızda bölmeler artık karışmaz. Parsel her ekran düzeni (örneğin "yalnız dizüstü" ve "dizüstü + 27 inç") için bölmelerin yerini ayrı ayrı hatırlar ve düzen değişince o düzenin yerleşimini geri yükler. Daha önce hiç görülmemiş bir düzende ekran dışında kalan bölmeler görünür alana çekilir. *Ayarlar → Düzen ve yedekler* bölümünden kapatılabilir.

### 🗂️ Sekmeler: birleştir ve ayır
Bir bölmeyi başlığından tutup başka bir bölmenin başlığına bırakın. Hedef vurgulanır ve ikisi **sekmeli tek bölme** olur. Bir sekmeyi başlık çubuğunun dışına sürüklerseniz yeniden ayrı bir bölmeye dönüşür. Başlık içinde yatay sürükleyerek sekmeleri sıralayabilir, fare tekerleğiyle aralarında geçebilirsiniz. Sekme çubuğu üstte ya da solda bir sütunda durabilir.

<p align="center"><img src="docs/screenshots/sekmeler.png" width="640" alt="Programlar ve Klasörler sekmeleri olan birleştirilmiş bölme"></p>

### 📐 Başlığa toplama ve çekmece
Ok düğmesine tıklayınca bölme yalnızca başlık çubuğu olarak kalır. Üzerine gelince yumuşakça açılır ve alttaki bölmeleri aşağı iter, kapanınca geri kaydırır. **Ekranın üstüne yaslanan** bir bölme çekmece gibi çalışır.

### 👆 Çift tıklayarak gizle
Masaüstünün boş bir yerine çift tıklayınca bütün bölmeler kaybolur, tekrar çift tıklayınca geri gelir. Bir masaüstü simgesine çift tıklamak bunu tetiklemez. Görünür kalmasını istediğiniz bölmeleri ayrıca işaretleyebilirsiniz.

### 🎨 Temalar ve renk tonları
- **Fluent · Klasik** akrilik cam ya da **Sıvı Cam** teması
- Koyu / açık mod; isterseniz Windows renk modunu izler
- Bölme başına renk tonu, opaklık (varsayılan / daha opak / tamamen saydam), başlık rengi ve yazı boyutu
- Tüm simgelere tek renk tonu ya da duvar kağıdıyla kaynaşan **Bukalemun** efekti

<p align="center"><img src="docs/screenshots/sivi-cam-renkli.png" alt="Sıvı Cam teması ve renk tonlu bölmeler"></p>

### 🧭 Sıralama kuralları
Masaüstüne yeni bir dosya geldiğinde kurallar yukarıdan aşağı denenir. İlk eşleşen kural dosyayı doğru bölmeye koyar. Koşul olarak **tür** (program, klasör, belge, resim, sistem simgesi), **uzantı** (`.pdf, .docx`) ya da **ad içerir** (`fatura`) kullanılabilir. Hiçbir kurala uymayan öğeler ve Geri Dönüşüm Kutusu gibi sistem simgeleri **Masaüstü bölmesine** gider.

<p align="center"><img src="docs/screenshots/ayarlar-kurallar.png" alt="Sıralama kuralları sayfası"></p>

### ⚙️ Ayarlar
Windows 11 görünümlü tek pencerede beş sayfa bulunur:

- **Genel:** tema, davranış, masaüstü simgeleri, yaslama
- **Bölmeler:** her bölmenin kendi ayarları
- **Sıralama kuralları**
- **Düzen ve yedekler**
- **Hakkında**

<table>
<tr>
<td><img src="docs/screenshots/ayarlar-genel.png" alt="Genel ayarlar"></td>
<td><img src="docs/screenshots/ayarlar-bolmeler.png" alt="Bölme ayarları"></td>
</tr>
</table>

### Ve dahası
| | |
|---|---|
| 🧲 **Yaslama** | Bölmeler diğer bölmelere, ekran kenarlarına ve ekranın orta çizgilerine yaslanır, hizalama kılavuzları görünür. Serbest taşımak için `Alt` tuşunu basılı tutun. |
| 🖱️ **Öğelerle çalışma** | Gerçek Windows simgeleri ve resim küçük resimleri gösterilir. `Ctrl` ya da alan seçerek çoklu seçim yapılır. Sürükle-bırak bölmeler arasında ve Gezgin'e/Gezgin'den, sürükleme görüntüsüyle birlikte çalışır. |
| ⌨️ **Kısayollar** | Yazmaya başlamak arar, `F2` yerinde yeniden adlandırır, `Delete` Geri Dönüşüm Kutusu'na taşır, `Enter` açar, `Ctrl`+`A` hepsini seçer, `Ctrl` + tekerlek simge boyutunu değiştirir, `Backspace` portalda üst klasöre çıkar. |
| 🔒 **Kilitleme** | Konum ve boyut kilitlenebilir. Tıklama ve sağ tık çalışmaya devam eder. |
| 💾 **Anlık görüntüler** | Bütün düzeni kaydedip tek tıkla geri yükleyin. Her gün otomatik yedek alınır, JSON ile dışa/içe aktarılabilir. |
| 🖥️ **Birden çok ekran** | İki ekran arasındaki bölmelerin yeri tek tıkla değiştirilir. |
| 🌐 **Dil** | Türkçe ve İngilizce, anında geçiş. |
| 🚀 **Başlangıç** | Windows ile başlar. Tepsi simgesinden her şeye ulaşılır. |
| 🛟 **Güvenlik ağı** | Program beklenmedik şekilde kapanırsa Windows masaüstü simgeleri otomatik olarak geri gelir. |

## İndir ve çalıştır

1. `dist\parsel.exe` dosyasını istediğiniz bir klasöre koyun ve çalıştırın. Kurulum gerekmez.
2. İlk açılışta masaüstünüz dört bölmeye dağıtılır (Masaüstü, Programlar, Klasörler, Dosyalar ve belgeler) ve ayarlar penceresi açılır.
3. Ayarlara sonra tepsi simgesinden ya da herhangi bir bölmeye sağ tıklayarak ulaşabilirsiniz.

Kurulum sihirbazı tercih ederseniz `build.bat`, Inno Setup 6 kuruluysa `Output\Parsel-Setup-<sürüm>.exe` dosyasını da üretir (örneğin `Parsel-Setup-1.2.4.exe`). Bu kurulum yönetici izni istemez. Kaldırıcı Parsel'i kapatır ve Windows masaüstü simgelerini geri açar.

## 🔄 Otomatik güncelleme

Parsel yeni sürümleri GitHub Releases üzerinden kendisi bulur:

1. **Ayarlar → Hakkında → Güncelleme kaynağı** alanına deponuzu yazın (`sahip/ad`, ör. `kullanici/parsel`).
2. Parsel açılıştan 20 saniye sonra ve günde bir kez denetler; yeni sürüm varsa tepside bildirim çıkar.
3. **Güncelle ve yeniden başlat** dediğinizde dosya indirilir, doğrulanır, kurulur ve Parsel yeniden açılır. Onayınız olmadan hiçbir şey kurulmaz.

| Kurulum türü | Nasıl güncellenir |
|---|---|
| Kurulum dosyasıyla kurulduysa | `Parsel-Setup-<sürüm>.exe` sessiz kipte çalışır, bitince Parsel yeniden başlar |
| Taşınabilir (zip'ten) | `parsel.exe` ve `parsel-cli.exe` yerinde değiştirilir; hata olursa eskisi geri konur |

İndirilen her dosya boyut, **SHA-256** (`SHA256SUMS.txt`) ve exe başlığıyla doğrulanır. Elle denetlemek için tepsi menüsünde **Güncellemeleri denetle** ya da `parsel-cli app.update`.

### Yeni sürüm yayınlamak

1. `Cargo.toml` içindeki `version` değerini artırın, `CHANGELOG.md`'ye `## <sürüm>` bölümünü yazın.
2. `release.bat` çalıştırın. `Output\` klasöründe şunlar oluşur:
   `Parsel-Setup-<sürüm>.exe`, `parsel.exe`, `parsel-cli.exe`, `SHA256SUMS.txt`
3. [GitHub CLI](https://cli.github.com) kuruluysa sürüm `v<sürüm>` etiketiyle otomatik yayınlanır; değilse bu dört dosyayı GitHub'da yeni bir Release'e elle yükleyin. Dosya adları bu şekilde kalmalıdır.

## Yapay zekânıza yaptırın: `parsel-cli`

Parsel, JSON çıktılı bir komut satırı aracıyla gelir. Claude Code, Codex veya Cursor gibi bir ajana şunu söylemeniz yeterli:

> “Önce `parsel-cli describe` çalıştır. Sonra faturalarımı *Faturalar* adlı yeni bir bölmeye topla ve simgeleri büyüt.”

```powershell
parsel-cli describe                                   # komutlar, ayarlar ve mevcut düzen
parsel-cli snapshot.save name="AI öncesi"             # geri dönüş noktası
parsel-cli fence.create name="Faturalar" x=1556 y=446 w=340 h=152
parsel-cli rules.add field=name value=fatura to=Faturalar
parsel-cli rules.apply                                # {"moved": 2}
parsel-cli fence.set fence="Faturalar" key=icon_size value=large
parsel-cli fence.merge fence="Klasörler" into="Programlar"
parsel-cli fence.create name="İndirilenler" folder="C:\Users\sen\Downloads"   # klasör portalı
parsel-cli set key=theme value=glass
```

Parsel açıksa komutlar adlandırılmış kanal üzerinden anında uygulanır. Kapalıysa yapılandırma dosyası güncellenir. Komutlar dosyaları taşımaz ya da silmez, yalnızca nerede gösterildiklerini değiştirir. Ajanlar için hazır talimat dosyası: [`docs/SKILL.md`](docs/SKILL.md).

## Kaynaktan derleme

**Windows'ta:** [Rust](https://rustup.rs) kurun ve `build.bat` dosyasını çalıştırın. Çıktı `dist\parsel.exe` ve `dist\parsel-cli.exe` olur.

**Linux'tan çapraz derleme:**
```bash
rustup target add x86_64-pc-windows-gnu
sudo apt install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
```

**Testler:** Platformdan bağımsız çekirdek (yapılandırma, eşitleme, kurallar, CLI) `cargo test` ile çalışır.

## Sorun giderme

| Sorun | Çözüm |
|---|---|
| Masaüstü simgelerim görünmüyor | *Ayarlar → Hakkında → Windows masaüstü simgelerini göster* düğmesine basın ya da `parsel.exe --restore-icons` çalıştırın. |
| Bölmeler sürüklenirken takılıyor | *Ayarlar → Genel → Arka plan bulanıklığı*'nı kapatın. |
| Yavaşlık ya da donma | Başlangıç süreleri ve yavaş simge yüklemeleri `%APPDATA%\Parsel\parsel.log` dosyasına yazılır. |
| Program kapandı | Ayrıntılar `%APPDATA%\Parsel\crash.log` dosyasındadır. |
| Yapılandırma nerede? | `%APPDATA%\Parsel\config.json`. Günlük yedekler aynı klasördeki `backups` klasöründedir. |

## Proje yapısı

```
src/
  config.rs        yapılandırma, anlık görüntü, yedek (serde)
  core.rs          ilk kurulum, masaüstü eşitleme, kurallar
  commands.rs      parsel-cli komutları
  desktop.rs       tür tespiti, görünen ad, kurallar, sıralama
  i18n*.rs         Türkçe / İngilizce
  win/             Win32 katmanı: kabuk, simgeler, Direct2D, kancalar, kanal, sürükle-bırak
  ui/              bölme penceresi, yönetici, menüler, ayarlar, yardımcı pencereler
  bin/parsel-cli.rs
resources/         simge, manifest (PerMonitorV2 DPI), kılavuz
docs/
  screenshots/     README ekran görüntüleri
  media/           tanıtım videosu, GIF, logo
  SKILL.md         yapay zekâ ajanları için talimat
dist/              hazır parsel.exe ve parsel-cli.exe
build.bat, installer.iss
```

<details>
<summary>Ekran görüntüleri ve video hakkında</summary>

Görüntüler ve video, Parsel'in tasarımı birebir uygulanarak 1920×1080 bir masaüstü üzerinde render edildi. Bölmelerin düzeni, renkleri, sekmeleri, ayarlar penceresi ve `parsel-cli` komutları programdakilerle aynıdır.

Şunlar temsilidir:
- **Duvar kağıdı ve görev çubuğu**
- **Uygulama/dosya simgeleri:** Windows'ta gerçek kabuk simgeleri görünür.
- **Cam bulanıklığı:** Windows'un akrilik efektinin taklididir.

</details>
