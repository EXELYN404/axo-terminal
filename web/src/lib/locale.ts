import type { SubscriptionStatus } from "../../shared/types";

/**
 * The language the interface is being read in. Prices follow it, so a person in
 * Indonesia sees rupiah and a person elsewhere sees dollars.
 */
export type Language = "id" | "en";

export function detectLanguage(): Language {
  if (typeof navigator === "undefined") return "en";
  const tags = [navigator.language, ...(navigator.languages ?? [])];
  return tags.some((tag) => tag?.toLowerCase().startsWith("id")) ? "id" : "en";
}

export function resolveLanguage(preference: "auto" | Language): Language {
  return preference === "auto" ? detectLanguage() : preference;
}

export type PlanCopy = {
  language: Language;
  price: string;
  compareAt: string;
  period: string;
  badge: string;
  upgrade: string;
  features: string[];
  deviceTitle: string;
  deviceHint: string;
  copy: string;
  copied: string;
  pay: string;
  payRenew: string;
  verifyPlaceholder: string;
  verify: string;
  verifying: string;
  activeUntil: (date: string) => string;
  freeNote: string;
  freeQuota: (used: number, limit: number) => string;
  checkoutHint: string;
};

const FEATURES_ID = [
  "AI Voice Call Tanpa Batas (24 jam + semua suara natural)",
  "Smart Morning & Evening Briefing Call (laporan pagi & malam otomatis)",
  "Unlimited Background Autopilot (agen otonom terjadwal + telepon laporan selesai)",
  "AXO AGENT DocVault & Voice Co-Editing (audit lintas dokumen & revisi file saat menelepon)",
  "Priority Instant In-App Updates (akses pembaruan tercepat langsung di dalam aplikasi)",
];

const FEATURES_EN = [
  "Unlimited AI Voice Call (24 hours a day, every natural voice)",
  "Smart Morning & Evening Briefing Call (automatic day and night reports)",
  "Unlimited Background Autopilot (scheduled autonomous agents that call you back)",
  "AXO AGENT DocVault & Voice Co-Editing (cross-document audit and file edits mid-call)",
  "Priority Instant In-App Updates (day-zero builds delivered inside the app)",
];

export function planCopy(language: Language): PlanCopy {
  if (language === "id") {
    return {
      language,
      price: "Rp 40.000",
      compareAt: "Rp 99.000",
      period: "/ bulan",
      badge: "8 AXO AGENT Pass • Hemat 60%",
      upgrade: "Upgrade ke Pro",
      features: FEATURES_ID,
      deviceTitle: "Device ID perangkat ini",
      deviceHint:
        "Tempel Device ID ini di kolom Pesan Dukungan saat membayar, supaya satu pembayaran terkunci untuk satu perangkat.",
      copy: "Salin",
      copied: "Tersalin",
      pay: "Bayar Rp 40.000 via Trakteer",
      payRenew: "Perpanjang Rp 40.000 via Trakteer",
      verifyPlaceholder: "Masukkan Order ID atau Email Trakteer",
      verify: "Verifikasi & Aktifkan",
      verifying: "Memverifikasi…",
      activeUntil: (date) => `AXO AGENT Pro aktif sampai ${date}`,
      freeNote: "Kamu memakai AXO AGENT Free.",
      freeQuota: (used, limit) => `Voice Call hari ini ${used}/${limit}`,
      checkoutHint: "1 AXO AGENT Pass = Rp 5.000, jadi 8 pass = Rp 40.000 untuk 30 hari.",
    };
  }
  return {
    language,
    price: "$2.99",
    compareAt: "$6.99",
    period: "/ month",
    badge: "Save 57%",
    upgrade: "Upgrade to Pro",
    features: FEATURES_EN,
    deviceTitle: "This device's Device ID",
    deviceHint:
      "Paste this Device ID into the Trakteer support message so one payment stays locked to one device.",
    copy: "Copy",
    copied: "Copied",
    pay: "Pay $2.99 via Trakteer",
    payRenew: "Renew for $2.99 via Trakteer",
    verifyPlaceholder: "Enter your Trakteer order ID or email",
    verify: "Verify & activate",
    verifying: "Verifying…",
    activeUntil: (date) => `AXO AGENT Pro is active until ${date}`,
    freeNote: "You are on AXO AGENT Free.",
    freeQuota: (used, limit) => `Voice calls today ${used}/${limit}`,
    checkoutHint: "One AXO AGENT Pass is Rp 5.000, so 8 passes make Rp 40.000 for 30 days.",
  };
}

/**
 * Small interface strings that sit beside the plan card. Keeping them here means
 * an English build never shows an Indonesian label and the reverse.
 */
export type UiCopy = {
  testVoice: string;
  autoIncoming: string;
  bargeIn: string;
  checkUpdates: string;
  close: string;
  quickActions: string;
  quickActionsHint: string;
  actionsLabel: string;
  actionClipboard: string;
  actionClipboardHint: string;
  actionCall: string;
  actionCallHint: string;
  actionNewChat: string;
  actionNewChatHint: string;
  actionGoals: string;
  actionGoalsHint: string;
  actionAbout: string;
  actionAboutHint: string;
  clipboardTitle: string;
  clipboardSubtitle: string;
  clipboardRead: string;
  clipboardEmpty: string;
  clipboardBlocked: string;
  clipboardPlaceholder: string;
  clipboardSummarise: string;
  clipboardReply: string;
  clipboardExplain: string;
  clipboardRemember: string;
  clipboardWorking: string;
  clipboardContinue: string;
  settingsTitle: string;
  settingsSubtitle: string;
  appearance: string;
  dark: string;
  light: string;
  language: string;
  auto: string;
  indonesian: string;
  english: string;
  mascotAnimation: string;
  mascotAnimationHint: string;
  executionKicker: string;
  executionManual: string;
  executionNormal: string;
  executionAuto: string;
  executionManualHint: string;
  executionNormalHint: string;
  executionAutoHint: string;
  engineKicker: string;
  zeroSetup: string;
  zeroSetupHint: string;
  fullQuota: string;
  fullQuotaHint: string;
  active: string;
  monthlyBudget: string;
  models: string;
  providers: string;
  requests: string;
  strategy: string;
  balanced: string;
  smartest: string;
  fastest: string;
  reliable: string;
  provider: string;
  pasteKey: string;
  addKey: string;
  keysEncrypted: string;
  voiceKicker: string;
  pipecatStatus: string;
  pipecatOnline: string;
  pipecatOffline: string;
  pipecatUrlPlaceholder: string;
  voiceLabel: string;
  voiceTestLine: string;
  ringtone: string;
  listen: string;
  checkStatus: string;
  updatesKicker: string;
  aboutKicker: string;
  aboutLine: string;
  aboutSmall: string;
  memoryKicker: string;
  memorySearch: string;
  memoryEmpty: string;
  memoryAddPlaceholder: string;
  memoryAdd: string;
  kindFact: string;
  kindPreference: string;
  kindPerson: string;
  kindGoal: string;
  memorySave: string;
  memoryCancel: string;
  voiceAria: string;
  ringtoneAria: string;
  run: string;
  runStop: string;
  runTitle: string;
  runPreparing: string;
  runDownloadingPython: string;
  runRunning: string;
  runDone: string;
  runFailed: string;
  runTimeout: string;
  runStopped: string;
  runSave: string;
  runDiscard: string;
  runClose: string;
  runSaved: string;
  runOutputEmpty: string;
  runChangedFiles: string;
  runNoChanges: string;
  runEnginePython: string;
  runEngineBun: string;
  runEnginePyodide: string;
  runEngineQuickJS: string;
  runEngineWebContainer: string;
  runEntry: (entry: string) => string;
  runLocked: string;
};

export function uiCopy(language: Language): UiCopy {
  if (language === "id") {
    return {
      testVoice: "Tes Suara",
      autoIncoming: "Panggilan Masuk Otomatis dari Goals",
      bargeIn: "Barge-In",
      checkUpdates: "Periksa Pembaruan",
      close: "Tutup",
      quickActions: "Aksi Cepat",
      quickActionsHint: "Mau ke mana sekarang?",
      actionsLabel: "Buka aksi AXO AGENT",
      actionClipboard: "Clipboard",
      actionClipboardHint: "Ringkas, balas, atau ingat teks yang kamu salin",
      actionCall: "Telepon AXO AGENT",
      actionCallHint: "Mulai panggilan suara dua arah",
      actionNewChat: "Chat Baru",
      actionNewChatHint: "Mulai percakapan dari awal",
      actionGoals: "Goals",
      actionGoalsHint: "Lihat dan atur target kamu",
      actionAbout: "Tentang AXO AGENT",
      actionAboutHint: "Versi, mesin, dan lisensi",
      clipboardTitle: "Clipboard",
      clipboardSubtitle: "Tempel atau baca teks, lalu minta AXO AGENT mengolahnya",
      clipboardRead: "Baca clipboard",
      clipboardEmpty: "Clipboard kosong. Tempel teks di bawah.",
      clipboardBlocked: "Akses clipboard diblokir di sini. Tempel teks di bawah.",
      clipboardPlaceholder: "Tempel pesan, paragraf, atau tautan",
      clipboardSummarise: "Ringkas",
      clipboardReply: "Draf balasan",
      clipboardExplain: "Jelaskan",
      clipboardRemember: "Ingat",
      clipboardWorking: "Memproses…",
      clipboardContinue: "Lanjutkan di chat",
      settingsTitle: "Pengaturan",
      settingsSubtitle: "Atur cara AXO AGENT berjalan di perangkat ini.",
      appearance: "Tampilan",
      dark: "Gelap",
      light: "Terang",
      language: "Bahasa",
      auto: "Otomatis",
      indonesian: "Indonesia",
      english: "English",
      mascotAnimation: "Animasi maskot",
      mascotAnimationHint: "Tetap gerakkan maskot walau mode Kurangi Gerakan aktif.",
      executionKicker: "Mode eksekusi agen",
      executionManual: "Manual",
      executionNormal: "Normal",
      executionAuto: "Otomatis",
      executionManualHint: "AXO AGENT bertanya sebelum menjalankan alat atau menulis berkas.",
      executionNormalHint: "Alat baca jalan sendiri; penulisan berkas tetap minta izin.",
      executionAutoHint: "AXO AGENT menulis ke workspace tanpa bertanya. Cocok untuk proyek coba-coba.",
      engineKicker: "Mesin AI & kuota",
      zeroSetup: "Tanpa Setup",
      zeroSetupHint: "Tanpa API key. AXO AGENT memilih dari kumpulan gratis bawaan di semua mode.",
      fullQuota: "Kuota Penuh",
      fullQuotaHint: "Tambah API key gratis untuk miliaran token per bulan dan cadangan.",
      active: "Aktif",
      monthlyBudget: "Anggaran token bulanan",
      models: "model",
      providers: "penyedia",
      requests: "permintaan",
      strategy: "Strategi routing",
      balanced: "Seimbang",
      smartest: "Terpintar",
      fastest: "Tercepat",
      reliable: "Andal",
      provider: "Penyedia",
      pasteKey: "Tempel API key",
      addKey: "Tambah API key",
      keysEncrypted: "API key dienkripsi mesin Rust dan tidak pernah keluar dari perangkat ini.",
      voiceKicker: "Panggilan Suara AI",
      pipecatStatus: "Status mesin Pipecat",
      pipecatOnline: "online",
      pipecatOffline: "offline",
      pipecatUrlPlaceholder: "URL server Pipecat (opsional)",
      voiceLabel: "Suara AXO AGENT",
      voiceTestLine: "Halo, ini tes suara AXO AGENT.",
      ringtone: "Nada dering",
      listen: "Dengarkan",
      checkStatus: "Cek status",
      updatesKicker: "Pembaruan",
      aboutKicker: "Tentang",
      aboutLine: "AXO AGENT oleh Exelyn Research",
      aboutSmall: "Versi {v} · privasi, mesin, dan lisensi",
      memoryKicker: "Memori",
      memorySearch: "Cari yang diingat AXO AGENT",
      memoryEmpty: "Belum ada. Tulis “ingat: …” di chat, atau tambah fakta di bawah.",
      memoryAddPlaceholder: "Tambah sesuatu yang AXO AGENT harus ingat",
      memoryAdd: "Tambah",
      kindFact: "fakta",
      kindPreference: "preferensi",
      kindPerson: "orang",
      kindGoal: "tujuan",
      memorySave: "Simpan memori",
      memoryCancel: "Batal",
      voiceAria: "Suara",
      ringtoneAria: "Nada dering",
      run: "Jalankan",
      runStop: "Hentikan",
      runTitle: "Jalankan proyek",
      runPreparing: "Menyiapkan salinan proyek…",
      runDownloadingPython: "Menyiapkan Python (unduh sekali)…",
      runRunning: "Berjalan…",
      runDone: "Selesai",
      runFailed: "Gagal",
      runTimeout: "Batas waktu tercapai",
      runStopped: "Dihentikan",
      runSave: "Simpan ke proyek",
      runDiscard: "Buang hasil",
      runClose: "Tutup",
      runSaved: "Tersimpan ke proyek",
      runOutputEmpty: "Tidak ada output.",
      runChangedFiles: "Perubahan file",
      runNoChanges: "Tidak ada file yang berubah.",
      runEnginePython: "Python · lokal",
      runEngineBun: "Bun · lokal",
      runEnginePyodide: "Python · Pyodide",
      runEngineQuickJS: "JS · QuickJS",
      runEngineWebContainer: "Node · WebContainers",
      runEntry: (entry) => `Menjalankan ${entry}`,
      runLocked: "Proyek ini sedang berjalan di jendela lain.",
    };
  }
  return {
    testVoice: "Test voice",
    autoIncoming: "Incoming calls from Goals",
    bargeIn: "Barge-in",
    checkUpdates: "Check for updates",
    close: "Close",
    quickActions: "Quick actions",
    quickActionsHint: "Where to next?",
    actionsLabel: "Open AXO AGENT actions",
    actionClipboard: "Clipboard",
    actionClipboardHint: "Summarise, reply to, or remember copied text",
    actionCall: "Call AXO AGENT",
    actionCallHint: "Start a two-way voice call",
    actionNewChat: "New chat",
    actionNewChatHint: "Start a fresh conversation",
    actionGoals: "Goals",
    actionGoalsHint: "See and set your targets",
    actionAbout: "About AXO AGENT",
    actionAboutHint: "Version, engine, and licenses",
    clipboardTitle: "Clipboard",
    clipboardSubtitle: "Paste or read text, then let AXO AGENT work on it",
    clipboardRead: "Read clipboard",
    clipboardEmpty: "The clipboard is empty. Paste below instead.",
    clipboardBlocked: "Clipboard access is blocked here. Paste below instead.",
    clipboardPlaceholder: "Paste a message, a paragraph, or a link",
    clipboardSummarise: "Summarise",
    clipboardReply: "Draft a reply",
    clipboardExplain: "Explain",
    clipboardRemember: "Remember",
    clipboardWorking: "Working…",
    clipboardContinue: "Continue in chat",
    settingsTitle: "Settings",
    settingsSubtitle: "Shape how AXO AGENT runs on this device.",
    appearance: "Appearance",
    dark: "Dark",
    light: "Light",
    language: "Language",
    auto: "Auto",
    indonesian: "Indonesia",
    english: "English",
    mascotAnimation: "Mascot animation",
    mascotAnimationHint: "Keep the mascot moving even when Reduce Motion is on.",
    executionKicker: "Agent execution mode",
    executionManual: "Manual",
    executionNormal: "Normal",
    executionAuto: "Auto",
    executionManualHint: "AXO AGENT asks before any tool runs or any file is written.",
    executionNormalHint: "Read-only tools run on their own; writes still need your approval.",
    executionAutoHint: "AXO AGENT writes to the workspace without asking. Best for scratch projects.",
    engineKicker: "AI engine & quota",
    zeroSetup: "Zero-Setup",
    zeroSetupHint: "No API key. AXO AGENT routes across the built-in free pool in every mode.",
    fullQuota: "Full Quota",
    fullQuotaHint: "Add free-tier keys for billions of tokens a month and failover.",
    active: "Active",
    monthlyBudget: "Monthly token budget",
    models: "models",
    providers: "providers",
    requests: "requests",
    strategy: "Routing strategy",
    balanced: "Balanced",
    smartest: "Smartest",
    fastest: "Fastest",
    reliable: "Reliable",
    provider: "Provider",
    pasteKey: "Paste key",
    addKey: "Add key",
    keysEncrypted: "Keys are encrypted at rest by the Rust engine and never leave this device.",
    voiceKicker: "AI Voice Call",
    pipecatStatus: "Pipecat engine status",
    pipecatOnline: "online",
    pipecatOffline: "offline",
    pipecatUrlPlaceholder: "Pipecat server URL (optional)",
    voiceLabel: "AXO AGENT voice",
    voiceTestLine: "Hello, this is an AXO AGENT voice test.",
    ringtone: "Ringtone",
    listen: "Listen",
    checkStatus: "Check status",
    updatesKicker: "Updates",
    aboutKicker: "About",
    aboutLine: "AXO AGENT by Exelyn Research",
    aboutSmall: "Version {v} · privacy, engine and licenses",
    memoryKicker: "Memory",
    memorySearch: "Search what AXO AGENT remembers",
    memoryEmpty: "Nothing yet. Say “remember: …” in a chat, or add a fact below.",
    memoryAddPlaceholder: "Add something AXO AGENT should remember",
    memoryAdd: "Add",
    kindFact: "fact",
    kindPreference: "preference",
    kindPerson: "person",
    kindGoal: "goal",
    memorySave: "Save memory",
    memoryCancel: "Cancel",
    voiceAria: "Voice",
    ringtoneAria: "Ringtone",
    run: "Run",
    runStop: "Stop",
    runTitle: "Run project",
    runPreparing: "Preparing a copy of the project…",
    runDownloadingPython: "Preparing Python (one-time download)…",
    runRunning: "Running…",
    runDone: "Done",
    runFailed: "Failed",
    runTimeout: "Time limit reached",
    runStopped: "Stopped",
    runSave: "Save to project",
    runDiscard: "Discard result",
    runClose: "Close",
    runSaved: "Saved to project",
    runOutputEmpty: "No output.",
    runChangedFiles: "Changed files",
    runNoChanges: "No files changed.",
    runEnginePython: "Python · local",
    runEngineBun: "Bun · local",
    runEnginePyodide: "Python · Pyodide",
    runEngineQuickJS: "JS · QuickJS",
    runEngineWebContainer: "Node · WebContainers",
    runEntry: (entry) => `Running ${entry}`,
    runLocked: "This project is already running in another window.",
  };
}

/** Every string on the sign-in gate and the Settings account card. */
export type AuthCopy = {
  welcome: string;
  subtitle: string;
  loginTab: string;
  registerTab: string;
  name: string;
  namePlaceholder: string;
  email: string;
  emailPlaceholder: string;
  password: string;
  passwordPlaceholder: string;
  showPassword: string;
  hidePassword: string;
  submitLogin: string;
  submitRegister: string;
  working: string;
  note: string;
  deviceLimitTitle: string;
  deviceLimitBody: string;
  replace: string;
  cancel: string;
  account: string;
  devices: (active: number, max: number) => string;
  logout: string;
  loggingOut: string;
  freeBadge: string;
  proBadge: string;
};

export function authCopy(language: Language): AuthCopy {
  if (language === "id") {
    return {
      welcome: "Selamat Datang di AXO AGENT",
      subtitle: "Satu akun, satu ruang kerja yang tenang.",
      loginTab: "Masuk",
      registerTab: "Daftar",
      name: "Nama Lengkap",
      namePlaceholder: "Nama yang AXO AGENT panggil",
      email: "Email",
      emailPlaceholder: "kamu@email.com",
      password: "Kata Sandi",
      passwordPlaceholder: "Minimal 6 karakter",
      showPassword: "Tampilkan kata sandi",
      hidePassword: "Sembunyikan kata sandi",
      submitLogin: "Masuk ke AXO AGENT",
      submitRegister: "Buat akun",
      working: "Memproses…",
      note: "Satu akun untuk sinkronisasi otomatis AXO AGENT Pro di hingga 2 perangkat.",
      deviceLimitTitle: "Batas 2 perangkat aktif tercapai — Gantikan perangkat lama?",
      deviceLimitBody:
        "Akun ini sudah aktif di dua perangkat. Menggantikan perangkat terlama membuat perangkat ini langsung menjadi AXO AGENT Pro.",
      replace: "Gantikan perangkat lama",
      cancel: "Batal",
      account: "Akun",
      devices: (active, max) => `${active}/${max} Perangkat`,
      logout: "Keluar",
      loggingOut: "Keluar…",
      freeBadge: "AXO AGENT Free",
      proBadge: "AXO AGENT Pro",
    };
  }
  return {
    welcome: "Welcome to AXO AGENT",
    subtitle: "One account, one calm workspace.",
    loginTab: "Sign in",
    registerTab: "Register",
    name: "Full name",
    namePlaceholder: "The name AXO AGENT uses",
    email: "Email",
    emailPlaceholder: "you@email.com",
    password: "Password",
    passwordPlaceholder: "At least 6 characters",
    showPassword: "Show password",
    hidePassword: "Hide password",
    submitLogin: "Sign in to AXO AGENT",
    submitRegister: "Create account",
    working: "Working…",
    note: "One account keeps AXO AGENT Pro in sync on up to 2 devices.",
    deviceLimitTitle: "Two active devices reached — replace the oldest one?",
    deviceLimitBody:
      "This account is already active on two devices. Replacing the oldest one makes this device AXO AGENT Pro right away.",
    replace: "Replace the oldest device",
    cancel: "Cancel",
    account: "Account",
    devices: (active, max) => `${active}/${max} devices`,
    logout: "Sign out",
    loggingOut: "Signing out…",
    freeBadge: "AXO AGENT Free",
    proBadge: "AXO AGENT Pro",
  };
}

export function pillLabel(status: SubscriptionStatus | null, language: Language) {
  const copy = planCopy(language);
  if (status?.tier === "pro") return { tier: "pro" as const, text: "AXO AGENT Pro", hint: "" };
  const short = language === "id" ? "Upgrade" : "Upgrade";
  return { tier: "free" as const, text: "AXO AGENT Free", hint: short, long: copy.upgrade };
}
