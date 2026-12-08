# Fazo — ish stoli ilovasi

Fazo (vazifalar tizimi) uchun macOS va Windows ilovasi. Ilova [fazo-task.vercel.app](https://fazo-task.vercel.app)
saytini alohida oynada ochadi va unga tizim imkoniyatlarini qo‘shadi: Dock / vazifalar panelidagi belgi (badge),
tizim bildirishnomalari, kompyuter yonganda ochilish, fayllarni «Yuklanmalar» papkasiga saqlash, o‘z-o‘zini yangilash.

Saytdagi o‘zgarishlar ilovada darhol ko‘rinadi (ilova jonli saytni ochadi). Faqat ilova qobig‘i o‘zgarganda yangi reliz
chiqariladi, o‘rnatilgan ilovalar uni o‘zi yuklab oladi.

## Yuklab olish

| Tizim | Fayl |
| --- | --- |
| macOS 11+ (Apple Silicon va Intel) | [Fazo.dmg](https://github.com/uzbtrust/fazo-desktop/releases/latest/download/Fazo.dmg) |
| Windows 10/11 (64-bit) | [Fazo-Setup.exe](https://github.com/uzbtrust/fazo-desktop/releases/latest/download/Fazo-Setup.exe) |

Bu havolalar doim eng so‘nggi versiyani beradi. Barcha versiyalar: [Releases](https://github.com/uzbtrust/fazo-desktop/releases).

## Birinchi ochilish

Ilova Apple / Microsoft sertifikati bilan imzolanmagan, shuning uchun tizim birinchi marta ogohlantiradi. Bu bir marta
qilinadi; keyingi ochilishlar va yangilanishlar odatdagidek ishlaydi.

### macOS

1. `Fazo.dmg` ni oching va **Fazo** ni **Applications** papkasiga torting.
2. Fazo’ni oching. macOS «“Fazo” Not Opened» (rus tilida: «Не удалось открыть “Fazo”») oynasini ko‘rsatadi —
   **Done** («Готово») tugmasini bosing.
3. **System Settings → Privacy & Security** («Системные настройки → Конфиденциальность и безопасность») ni oching,
   pastga tushing: «“Fazo” was blocked…» yozuvi yonida **Open Anyway** («Всё равно открыть») ni bosing va parol /
   Touch ID bilan tasdiqlang. Chiqqan oynada yana **Open Anyway** ni bosing.

Agar bu yo‘l ishlamasa, Terminal’da bitta buyruq yetarli:

```sh
xattr -dr com.apple.quarantine /Applications/Fazo.app
```

Ovozli xabar yozilganda macOS bir marta mikrofonga ruxsat so‘raydi.

### Windows

1. `Fazo-Setup.exe` ni ishga tushiring. «Windows protected your PC» («Система Windows защитила ваш компьютер»)
   oynasida **More info** («Подробнее») → **Run anyway** («Выполнить в любом случае») ni bosing.
2. O‘rnatish administrator huquqisiz, faqat joriy foydalanuvchi uchun bo‘ladi (`%LOCALAPPDATA%\Fazo`).
   WebView2 yo‘q bo‘lsa, o‘rnatuvchi uni o‘zi yuklab o‘rnatadi.

## Nimalar bor

- Bitta asosiy oyna (o‘lcham, joylashuv va kattalashtirilgan holat eslab qolinadi), oddiy tizim sarlavhasi.
- Ochilishda kichik sahifa: sayt ochilmasa «Internetga ulanib bo‘lmadi» va **Qayta urinish**; internet qaytganda o‘zi ochiladi.
- Kirish holati (cookie, localStorage) qayta ishga tushirish va yangilanishdan keyin ham saqlanadi.
- Faqat Fazo sayti ilova ichida ochiladi. Boshqa havolalar, `mailto:`, `tel:`, `tg:` va `t.me` tizimning odatiy
  dasturida ochiladi. Fazo’ning `target=_blank` havolalari (masalan, biriktirilgan fayl) ilovaning ikkinchi oynasida ochiladi.
- Yuklab olinadigan fayllar «Yuklanmalar» (Downloads) papkasiga takrorlanmas nom bilan saqlanadi va Finder /
  Explorer’da ko‘rsatiladi.
- Fayl tanlash, rasmni joylash (paste) va fayllarni sahifaga sudrab tashlash ishlaydi; mikrofon (ovozli xabar) ishlaydi.
- Masshtab: ⌘/Ctrl + `+` / `−` / `0`; qayta yuklash: ⌘/Ctrl + R; to‘liq ekran: ⌃⌘F (macOS), F11 (Windows).
- Ikkinchi marta ishga tushirilsa, ochiq oyna oldinga chiqadi.
- macOS: oynani yopish ilovani Dock’da qoldiradi (Dock’dagi belgini bosish oynani qaytaradi), ⌘Q — chiqish.
  Menyu o‘zbekcha: Fazo haqida, Yangilanishni tekshirish…, Kompyuter yonganda ochilsin, Tahrirlash, Ko‘rinish, Oyna.
- Windows: oynani yopish ilovadan chiqadi; menyu satri va tray yo‘q.
- Yangilanish: ishga tushgandan bir necha soniya keyin va har 6 soatda tekshiriladi. Yangi versiya fonda yuklanadi,
  keyin «Yangi versiya tayyor» oynasi chiqadi: **Qayta ishga tushirish** yoki **Keyinroq** (keyingi ochilishda o‘rnatiladi).
  Xatolar foydalanuvchiga ko‘rsatilmaydi, faqat jurnalga yoziladi.

Jurnal (log): macOS `~/Library/Logs/uz.fazo.desktop/fazo.log`, Windows `%LOCALAPPDATA%\uz.fazo.desktop\logs\fazo.log`.

## Reliz chiqarish

```sh
scripts/bump.sh 1.0.1             # Cargo.toml, package.json, Cargo.lock; commit va v1.0.1 tegi
git push && git push origin v1.0.1
```

Teg GitHub Actions’dagi `release` jarayonini ishga tushiradi: macOS universal `.dmg` (arm64 + x86_64), Windows NSIS
`.exe`, yangilanish fayllari va imzolari, `latest.json`, hamda doimiy nomli `Fazo.dmg` / `Fazo-Setup.exe`. Hammasi
tayyor bo‘lgach reliz «Latest» sifatida e’lon qilinadi va havolalar tekshiriladi.

Yangilanish imzosi uchun yopiq kalit repoda emas: u GitHub Actions secret’ida (`TAURI_SIGNING_PRIVATE_KEY`) va
egasining kompyuterida (`~/.tauri/fazo-desktop.key`). Kalit yo‘qolsa, o‘rnatilgan ilovalar yangilanishni qabul qila olmaydi —
zaxira nusxasini saqlang. Ochiq kalit `src-tauri/tauri.conf.json` da.

Ilova belgilari `assets/icon-source.svg` dan yasaladi: `npm run icons` (macOS’da).

## Ishlab chiqish

Kerak: Rust (stable), Node.js 20+, macOS’da Xcode Command Line Tools.

```sh
npm ci
npm run dev        # debug build, production sayt bilan
```

### Sayt jamoasi uchun: lokal serverda sinash

Faqat **debug** build’da `FAZO_DEV_URL` sayt manzilini almashtiradi va o‘sha origin’ga ham bridge beriladi
(release build bu o‘zgaruvchini e’tiborsiz qoldiradi):

```sh
FAZO_DEV_URL=http://127.0.0.1:3400 npm run dev
```

`test/` da kichik sinov sahifasi bor (`node test/serve.mjs` — :3400): har bir bridge metodi uchun tugmalar, havolalar,
yuklab olish, fayl tanlash, sudrab tashlash va mikrofon. Server har bir so‘rovning User-Agent’ini va sahifa natijalarini
(`/beacon`) konsolga yozadi. `--features selftest` bilan yig‘ilgan build qo‘shimcha avtomatik tekshiruvlarni bajaradi
(`src-tauri/src/selftest.rs`); bu funksiya relizlarga kirmaydi.

---

## English summary

Fazo desktop is a thin [Tauri 2](https://v2.tauri.app) shell that opens https://fazo-task.vercel.app in a native window
on macOS (universal) and Windows (x64), adds native touches and updates itself from this repository's GitHub Releases.
Builds are unsigned by design (ad-hoc signature on macOS): first launch needs **Privacy & Security → Open Anyway** on
macOS (or `xattr -dr com.apple.quarantine /Applications/Fazo.app`) and **More info → Run anyway** on Windows.

Release: `scripts/bump.sh X.Y.Z && git push && git push origin vX.Y.Z`. Stable download links:
`https://github.com/uzbtrust/fazo-desktop/releases/latest/download/Fazo.dmg` and `…/Fazo-Setup.exe`.
Updater manifest: `…/releases/latest/download/latest.json`.

### Bridge contract (`window.fazoDesktop`)

```ts
window.fazoDesktop = {
  version: string,                        // shell version, e.g. "1.0.0"
  platform: "macos" | "windows" | "linux",
  fullscreen: boolean,                    // native full screen of the window; kept current by the shell
  badge(count: number): void,             // Dock badge (macOS) / taskbar overlay 1–9, "9+" (Windows); 0 clears
  notify(title: string, body: string): void, // system notification; clicking it brings the window to front
  theme(mode: "light" | "dark"): void,    // native title bar to match the site's theme
  autostart(): Promise<boolean>,          // is launch-at-login on
  setAutostart(on: boolean): Promise<boolean>, // returns the new state
  checkUpdate(): Promise<{ available: boolean; version?: string }>, // checks now; if available, runs the update flow
}
```

- Defined at document start, main frame, main window only, only on `https://fazo-task.vercel.app` (plus the
  `FAZO_DEV_URL` origin in debug builds). Secondary windows and other origins get no bridge and no IPC.
- `fullscreen` is correct when the page's head scripts run (initial window state, or the last state pushed in this
  window, cached in `sessionStorage` under `fazoDesktop:state`); the shell then confirms it asynchronously.
- `window.dispatchEvent(new Event("fazo-desktop"))` fires once when the bridge is ready (state confirmed by the shell
  and `DOMContentLoaded` passed) and on every `fullscreen` change. Read `window.fazoDesktop` when it fires.
- Methods never throw and promises never reject: invalid arguments are ignored; on failure `autostart()` /
  `setAutostart()` resolve to the actual state (`false` if unknown) and `checkUpdate()` to `{ available: false }`.
- `badge(count)` floors the number; negative/non-numbers are ignored. `notify(title, body)`: title ≤ 256, body ≤ 2048
  characters. macOS uses UNUserNotificationCenter: the first `notify` asks the system for permission; banners are shown
  also while Fazo is the active app (the site decides when to notify). Windows uses toast notifications.
- `theme(mode)` changes only the native title bar. On macOS the page's `prefers-color-scheme` keeps following the
  system theme, so the site's own «system» mode still works.
- `checkUpdate()` returns `{ available: true, version }` when a newer shell exists (download/install then continues
  in the background and ends with the native «Yangi versiya tayyor» dialog).
- User agent: the platform's normal WebView user agent + ` FazoDesktop/<version>`.
- Links and windows: other origins (`<a target="_blank">`, `window.open(url, "_blank", "noopener")` — also after an
  `await`, the shell does not block script-opened windows) open in the system browser; `mailto:`, `tel:`, `tg:` in their
  apps; the Fazo origin opens in a secondary in-app window (no bridge). `window.open("")` followed by
  `tab.location = url` works the same way. Downloads need `Content-Disposition: attachment` (or `<a download>`).
- IPC: the remote origin can call only these seven commands (`src-tauri/capabilities/fazo-remote.json`); no plugin,
  fs, shell, opener, http or window APIs. `window.__TAURI_INTERNALS__` exists (Tauri's IPC transport), but every other
  command is refused.
