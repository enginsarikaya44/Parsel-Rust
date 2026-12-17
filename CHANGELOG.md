# Değişiklik günlüğü

## 1.2.4
**Düzeltme**
- "Bu bilgisayar" simgesi gri kutu kalıyordu: Windows bu simge için "henüz hazır değil" (E_PENDING, 0x8000000A) döndürüyor ve hazırlığı isteyen iş parçacığının ileti kuyruğu üzerinden bitiriyor. Simge iş parçacıkları artık bu durumda iletileri işleyerek bekleyip yeniden soruyor.
- Son çare olarak sistem öğelerinin simgesi kayıt defterindeki `DefaultIcon` tanımından doğrudan okunuyor.
- Günlükte her yöntemin hata nedeni ayrı ayrı yazılıyor.

## 1.2.3
**Düzeltme**
- "Bu bilgisayar" ve kullanıcı klasörü gibi sanal öğelerin simgeleri bazı sistemlerde gri kutu olarak kalıyordu. Kabuk görüntü fabrikası hata ya da boş görüntü döndürünce simge artık Explorer'ın sistem simge listesinden alınıyor.
- Alınamayan simgeler nedeniyle birlikte `parsel.log` dosyasına yazılıyor.

## 1.2.2
**Düzeltme: bölmelerdeki simgeler**
- Yarı saydam kenarlarda ve gölgelerde görünen açık renkli saçaklar giderildi. Windows simgeleri düz alfa ile verir; artık Direct2D'ye vermeden önce alfa doğru biçimde çarpılıyor.
- Büyük simgeler (örneğin 256 px) bölme boyutuna alan ortalamasıyla küçültülüyor; doğrusal süzgecin yarattığı tırtık ve pürüz kalmadı.
- Simgeler aygıt pikseline hizalı ve kendi boyutunda (1:1) çiziliyor; yarım piksel kaymasından gelen bulanıklık yok.

## 1.2.1
**Performans**
- Metin düzenleri, satır yükseklikleri ve "…" kısaltma işaretleri artık önbellekte tutuluyor. Önceden her yeniden çizimde (örneğin fare bir simgenin üstünde gezerken) her öğe için birkaç DirectWrite nesnesi baştan oluşturuluyordu. Çizim ve animasyonlar belirgin biçimde daha az işlemci kullanıyor.
- Bölme çizilirken öğe listesi artık her seferinde kopyalanmıyor; arama süzgeci yalnızca sorgu ya da içerik değişince yeniden uygulanıyor.
- Uzun adların kısaltılması ikili aramayla yapılıyor (onlarca ölçüm yerine birkaç).
- Çoklu seçimde seçili öğe denetimi her öğe için listeyi taramıyor; kutuyla seçerken seçim değişmediyse yeniden çizim yapılmıyor.
- Düşük düzey fare kancası yalnızca **Masaüstüne çift tıklayınca bölmeleri gizle** açıkken kuruluyor. Kapalıyken sistemdeki fare hareketleri Parsel'e hiç uğramıyor.

## 1.2.0
**Yeni**
- **Otomatik güncelleme:** Parsel açılıştan 20 sn sonra ve günde bir kez GitHub Releases'ı denetler. Yeni sürüm varsa tepside bildirim çıkar; **Ayarlar → Hakkında → Güncelle ve yeniden başlat** ile indirilir, doğrulanır, kurulur ve program kendini yeniden başlatır. Siz onaylamadan hiçbir şey kurulmaz.
- Kurulumla gelen Parsel kurulum dosyasıyla (sessiz kurulum), taşınabilir Parsel ise exe'leri yerinde değiştirerek güncellenir; hata olursa eski exe geri konur.
- İndirilen dosyalar boyut, `SHA256SUMS.txt` içindeki SHA-256 özeti ve exe başlığıyla doğrulanır. Yalnızca HTTPS kullanılır.
- Tepsi menüsünde **Güncellemeleri denetle**; `parsel-cli app.update` komutu.
- Ayarlar → Hakkında: **Güncellemeler** bölümü (durum, sürüm notları, otomatik denetim anahtarı, güncelleme kaynağı).
- `release.bat`: derler, kurulum dosyasını ve `SHA256SUMS.txt`'yi üretir, `gh` kuruluysa GitHub'da sürümü yayınlar.

## 1.1.0
**Yeni**
- **Klasör portalı:** Bir bölme ya da sekme, herhangi bir klasörün içeriğini canlı gösterir. Alt klasörlere çift tıklayarak girilir; geri çıkmak için başlıktaki ‹ düğmesi ya da Backspace kullanılır. Portala bırakılan dosyalar o klasöre taşınır, işlem geri alınabilir. Portalın sıralaması ayrıca seçilebilir.
- **Bölme içinde arama:** Bölmeye tıklayıp yazmaya başlayınca öğeler süzülür. Enter ilk eşleşmeyi açar, Esc aramayı kapatır, Ctrl+F arama kutusunu açar.
- **Ekran düzenine göre otomatik yerleşim:** Her monitör düzeni için bölme yerleşimi ayrı hatırlanır; monitör takılıp çıkarılınca o düzenin yerleşimi geri gelir. Program kapalıyken düzen değiştiyse açılışta uygulanır. Hiç görülmemiş bir düzende ekran dışında kalan bölmeler görünür alana çekilir.
- `parsel-cli fence.create … folder=<yol>` ve `tab.add … folder=<yol>` ile portal oluşturma. `list` çıktısı portal içeriğini de gösterir.

**Değişen**
- Kurallar ve "Şuraya taşı" menüsü klasör portallarını hedef olarak kullanmaz; portal dosya sistemiyle çalışır.

## 1.0.1
- Fare kancası ayrı iş parçacığına taşındı: Parsel meşgulken sistem faresinin donması giderildi.
- Simgeler arka planda yükleniyor; OneDrive'da yalnızca bulutta duran dosyalar indirilmiyor.
- Gezgin'e giden komutlara ve tek kopya kontrolüne zaman aşımı eklendi.
- Başlangıç süreleri ve yavaş simge yüklemeleri `%APPDATA%\Parsel\parsel.log` dosyasına yazılıyor.

## 1.0.0
- İlk Rust sürümü.
