# 🦭 Fok — Masaüstü Pet

Windows masaüstünde yaşayan, pixel art bir fok. Saf Rust + Win32 `UpdateLayeredWindowIndirect` ile düşük bellekli şeffaf pencere, click-through, fizik, ihtiyaç sistemi, mağaza, mini oyunlar ve geliştirici modu.

![Fok masaüstünde](docs/screenshot.png)

## İndirme

Hazır sürüm: **[Fok 0.3.0](https://github.com/SadSeal5/seal-pet/releases/latest)**

- `Fok-portable.exe` (~2.4 MB) — kurulum gerektirmez, tüm görseller gömülü
- `Fok-Setup-0.3.0.exe` — NSIS kurulum sihirbazı (masaüstü + başlangıç menüsü kısayolu)
- `fok-notify.exe` — geliştirici modu olay bildirim CLI aracı
- `SHA256SUMS.txt` — dosya doğrulama özetleri

İmzasız olduğu için SmartScreen "bilinmeyen yayıncı" uyarısı verebilir: **Daha fazla bilgi → Yine de çalıştır**.

> Eski Electron v0.2.2 sürümü `legacy-electron` dalında korunmaktadır. Kayıt dosyaları (`%APPDATA%\seal-pet\save.json` ve `dev.json`) yeni Rust sürümüyle doğrudan uyumludur.

## Derleme ve Çalıştırma

Gereksinimler: Rust (`stable-x86_64-pc-windows-msvc`) ve Visual Studio C++ Build Tools (Windows SDK).

```powershell
cargo run --release -p seal-app --bin fok
```

Testler:

```powershell
cargo test --release --workspace
```

Dağıtım paketlerini (`dist/`) oluşturma:

```powershell
.\packaging\build-release.ps1
```

## Kontroller

| Etkileşim | Sonuç |
|---|---|
| Sol tık (fokun üstüne) | Sevme — kalpler, mutluluk +9, 2 saniyede bir +1 🐟 |
| Sürükle | Havada asılı kalır; bırakınca düşer, fırlatınca yuvarlanır |
| Çift tık | Kutlama spini |
| Sağ tık | Menü: Besle / Sev / Yıka / Oyna / Arkadaş çağır / Uyut / Mağaza / Oyunlar / Durum / Ayarlar / Geliştirici / Gizle / Çıkış |
| Topu sürükle | Fizikli top; fok peşinden koşar, burnunda dengeler |
| Balığı sürükle | Fok yaklaşıp yer |
| Süsü sürükle | Süsü masaüstünde istediğin yere taşı (konum kaydedilir) |
| Esc | Açık paneli / mini oyunu kapat |

## Geliştirici Modu

Fok, seçtiğin git deposunu izleyip çalışma akışına tepki verir. Olaylar yerel olarak `127.0.0.1:47654` üzerinde dinlenir.

```powershell
fok-notify.exe test pass "cargo test"
fok-notify.exe build fail "cargo build"
fok-notify.exe deploy pass production
fok-notify.exe note "kahve molasi"
```

## Mimari

- `crates/seal-core` — Pet simülasyonu, ihtiyaçlar, AI, mağaza, mini oyunlar, kayıt ve dev-mode çekirdeği
- `crates/seal-audio` — Win32 `PlaySoundW` bellek içi WAV sentezleyicisi
- `crates/seal-platform` — Win32 şeffaf katmanlı pencere (`UpdateLayeredWindowIndirect`), tek örnek kilidi, autostart, git izleyici ve HTTP sunucusu
- `crates/seal-app` — CPU sprite + `egui` rasterizer, gömülü varlıklar, sistem tepsisi ve `fok-notify` CLI
