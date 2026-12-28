# To-do List

Widget to-do kecil untuk desktop Windows 11. Selalu tampil di atas jendela lain, bisa disembunyikan ke tepi layar atau ke tray, dan ringan (sekitar 20–25 MB RAM).

![To-do List](docs/screenshot.png)

## Unduh dan jalankan

1. Buka halaman **Releases** repo ini, lalu unduh `todo-widget.exe` versi terbaru.
2. Simpan di folder tetap, misalnya `C:\Users\<nama>\AppData\Local\Programs\TodoWidget\`. Jangan jalankan dari folder Downloads kalau nanti mau menyalakan autostart (lihat [Autostart](#autostart)).
3. Klik dua kali `todo-widget.exe`. Tidak perlu instal apa pun.

### Peringatan "Windows protected your PC"

Exe ini belum ditandatangani secara digital, jadi Windows SmartScreen mungkin menampilkan peringatan saat pertama dibuka. Klik **More info**, lalu **Run anyway**. Peringatan ini hanya muncul sekali.

## Cara pakai

**Tugas**
- Ketik di **+ Tambah tugas…** lalu tekan Enter.
- Klik tugas untuk mencentang. Tugas yang selesai pindah ke bagian **Selesai** di bawahnya.
- Tugas yang terlalu panjang dipotong "…". Diamkan kursor di atasnya sebentar untuk melihat teks lengkapnya.

**Section**
- Klik **+ Section baru**, lalu pilih **To-do** (daftar tugas) atau **Catatan** (teks bebas).
- Klik judul section untuk membuka atau menutupnya.

**Mode edit** (ikon pensil di kanan atas, muncul saat kursor di atas widget)
- Ubah nama tugas dan section langsung di tempat. Tekan Enter untuk selesai.
- Hapus tugas atau section dengan tombol ✕. Section yang masih berisi akan minta konfirmasi dulu.
- Klik ✓ untuk keluar dari mode edit.

**Mengatur urutan**
- Tarik titik-titik (⋮⋮) di kiri tugas atau section untuk memindahkannya. Tugas bisa dipindah ke section lain.

**Jendela**
- Tarik bagian judul untuk memindahkan widget, dan tarik sudut kanan bawah untuk mengubah ukurannya.
- **Tab kecil di kanan atas** menyembunyikan widget ke tepi layar terdekat. Yang tersisa hanya tab tipis. Klik tab untuk memunculkannya lagi, atau tarik tab ke atas/bawah untuk menggesernya.
- **–** menyembunyikan widget ke tray (lihat di bawah).

## Pomodoro

Timer fokus kecil dengan dua mode: **Focus** dan **Break**. Teks timernya berbahasa Inggris.

- Klik **ikon jam** di kanan atas (muncul saat kursor di atas widget) untuk membuka panel timer.
- Pilih **Focus** atau **Break**. Pilihan cepatnya 20 / 40 / 60 menit untuk Focus dan 5 / 10 / 15 menit untuk Break. Tombol **−** / **+** menggeser waktu 1 menit (Focus 1–90 menit, Break 1–30 menit).
- Klik angka di panel untuk mengetik durasi sendiri. Menit dan detik punya kotak masing-masing; setelah 2 angka menit, kursor pindah sendiri ke detik (atau tekan Tab). Enter simpan, Esc batal.
- **Start** memulai timer, **Pause** / **Resume** menjeda dan melanjutkan, **Reset** mengembalikan ke durasi awal. Durasi yang terakhir kamu mulai diingat.
- Pindah ke mode lain saat timer berjalan akan **menjeda** timer itu. Sisa waktunya tidak hilang.
- Sisa waktu tampil di sebelah judul. Saat widget disembunyikan ke tepi layar, waktunya tampil tegak di tab. Saat widget di tray, waktunya ada di tooltip ikon tray.
- Saat waktu habis, terdengar bunyi notifikasi Windows dua kali (berhenti begitu kamu menekan **Start** atau **✕**, atau membuka panel timer), waktu berkedip, dan muncul tawaran untuk lanjut ke mode berikutnya (**Start** atau **✕**). Semua itu hilang sendiri setelah 30 detik. Break tidak pernah mulai sendiri.
- Menutup aplikasi (**Keluar**) menghentikan timer.

## Tray

Widget tidak tampil di taskbar. Saat disembunyikan dengan **–**, ikonnya ada di **ikon tersembunyi (^)** di pojok kanan taskbar.

- **Klik kiri** ikon: munculkan atau sembunyikan widget.
- **Klik kanan** ikon: menu **Tampilkan widget**, **Jalankan saat Windows mulai**, dan **Keluar**.

Supaya ikonnya selalu terlihat tanpa membuka (^), tarik ikon itu ke taskbar.

## Autostart

Nyalakan **Jalankan saat Windows mulai** dari menu tray atau dari **Settings**. Widget lalu ikut terbuka setiap kali kamu login ke Windows.

Windows mencatat **lokasi file** exe-nya. Kalau exe dipindah ke folder lain, buka sekali dari lokasi barunya dan catatan itu ikut diperbarui. Kalau exe dihapus, autostart berhenti tanpa pesan apa pun.

## Settings

Ikon pengaturan di kanan atas:
- **Style**: Frosted (kaca), Matte (gelap), atau Classic (terang)
- **Font size**: S, M, L, XL
- **Color**: 8 warna aksen
- **Jalankan saat Windows mulai**
- **Export ke Markdown**: simpan semua tugas dan catatan sebagai file `.md`

## Data

Semua tugas, catatan, dan pengaturan tersimpan otomatis di:

```
%APPDATA%\TodoWidget\board.json
```

Salin file itu untuk membuat cadangan atau memindahkan data ke komputer lain. Kalau file-nya rusak, widget menyimpannya sebagai `board.corrupt-<angka>.json` lalu mulai dengan board baru, jadi isinya masih bisa diselamatkan.

## Menghapus

1. Matikan **Jalankan saat Windows mulai** dulu, lalu pilih **Keluar** dari menu tray.
2. Hapus `todo-widget.exe`.
3. Kalau datanya juga mau dihapus, hapus folder `%APPDATA%\TodoWidget`.

## Build dari kode sumber

Butuh [Rust](https://rustup.rs) (toolchain MSVC) di Windows.

```
cargo build --release
```

Hasilnya ada di `target\release\todo-widget.exe`. Untuk memasangnya ke `%LOCALAPPDATA%\Programs\TodoWidget\` dan langsung membukanya:

```
powershell -ExecutionPolicy Bypass -File install.ps1
```

Dibuat dengan Rust dan [Slint](https://slint.dev). Font: [Geist](https://vercel.com/font) (SIL Open Font License, lihat `fonts/OFL.txt`).

## Lisensi

[MIT](LICENSE)
