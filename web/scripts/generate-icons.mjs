import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { cp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { promisify } from "node:util";
import sharp from "sharp";

const run = promisify(execFile);
const root = resolve(dirname(new URL(import.meta.url).pathname), "..");
const plushPath = resolve(root, "src/assets/companion/plush.png");
const plush = await readFile(plushPath);
const plushData = `data:image/png;base64,${plush.toString("base64")}`;

await mkdir(resolve(root, "public"), { recursive: true });

// The mascot is the only mark: no monogram, no letter A. The 204px plush is
// upscaled once here and composed into a dark plate so every launcher, PWA
// icon, and splash uses the same cream-and-blush character.
const plushBlush = await sharp(plush)
  .resize(780, 780, { kernel: "lanczos3" })
  .modulate({ hue: 322, saturation: 1.7 })
  .png()
  .toBuffer();
const blushData = `data:image/png;base64,${plushBlush.toString("base64")}`;

// The plush body has no face of its own: the web UI draws the face with CSS on
// top of it. Icons are static PNGs, so draw the same face (eyes, mouth, blush
// cheeks) here over the plush, scaled from the 68px avatar design size.
const faceSvg = (bx, by, size) => {
  const X = (f) => (bx + f * size).toFixed(2);
  const Y = (f) => (by + f * size).toFixed(2);
  const S = (f) => (f * size).toFixed(2);
  const fx = X(18 / 68), fy = Y(14 / 68), fw = S(33 / 68), fh = S(28 / 68);
  const rx = (Number(fw) * 0.45).toFixed(2);
  const eyeR = (Number(S(4 / 68)) / 2).toFixed(2);
  return `
  <defs>
    <radialGradient id="axo-face-g" cx="35%" cy="28%" r="80%">
      <stop offset="0" stop-color="#fff6ea"/>
      <stop offset="1" stop-color="#ecd0b4"/>
    </radialGradient>
  </defs>
  <rect x="${fx}" y="${fy}" width="${fw}" height="${fh}" rx="${rx}" fill="url(#axo-face-g)" stroke="#c7a98d" stroke-opacity="0.35" stroke-width="${S(0.6 / 68)}"/>
  <ellipse cx="${X(22.5 / 68)}" cy="${Y(32.5 / 68)}" rx="${S(3.5 / 68)}" ry="${S(2.5 / 68)}" fill="#e7a38b" fill-opacity="0.48"/>
  <ellipse cx="${X(46.5 / 68)}" cy="${Y(32.5 / 68)}" rx="${S(3.5 / 68)}" ry="${S(2.5 / 68)}" fill="#e7a38b" fill-opacity="0.48"/>
  <circle cx="${X(25.5 / 68)}" cy="${Y(26.5 / 68)}" r="${eyeR}" fill="#1a130e"/>
  <circle cx="${X(43.5 / 68)}" cy="${Y(26.5 / 68)}" r="${eyeR}" fill="#1a130e"/>
  <circle cx="${X(24.8 / 68)}" cy="${Y(25.7 / 68)}" r="${S(0.8 / 68)}" fill="#ffffff" fill-opacity="0.7"/>
  <circle cx="${X(42.8 / 68)}" cy="${Y(25.7 / 68)}" r="${S(0.8 / 68)}" fill="#ffffff" fill-opacity="0.7"/>
  <path d="M ${X(30.5 / 68)} ${Y(29.7 / 68)} Q ${X(34.5 / 68)} ${Y(32.6 / 68)} ${X(38.5 / 68)} ${Y(29.7 / 68)}" fill="none" stroke="#3b2a22" stroke-width="${S(0.9 / 68)}" stroke-linecap="round"/>`;
};

const plate = `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#18181B"/>
      <stop offset="1" stop-color="#09090B"/>
    </linearGradient>
    <radialGradient id="glow" cx="50%" cy="30%" r="70%">
      <stop offset="0" stop-color="#38BDF8" stop-opacity="0.22"/>
      <stop offset="1" stop-color="#38BDF8" stop-opacity="0"/>
    </radialGradient>
    <radialGradient id="disc" cx="50%" cy="35%" r="70%">
      <stop offset="0" stop-color="#FFFFFF"/>
      <stop offset="1" stop-color="#ECECEE"/>
    </radialGradient>
    <clipPath id="round"><rect width="1024" height="1024" rx="228"/></clipPath>
    <clipPath id="circle"><circle cx="512" cy="512" r="356"/></clipPath>
  </defs>
  <g clip-path="url(#round)">
    <rect width="1024" height="1024" fill="url(#bg)"/>
    <rect width="1024" height="1024" fill="url(#glow)"/>
    <rect x="14" y="14" width="996" height="996" rx="216" fill="none" stroke="#FFFFFF" stroke-opacity="0.09" stroke-width="4"/>
    <circle cx="512" cy="512" r="356" fill="url(#disc)"/>
    <g clip-path="url(#circle)">
      <image href="${blushData}" x="172" y="192" width="680" height="680" preserveAspectRatio="xMidYMid meet"/>
      ${faceSvg(172, 192, 680)}
    </g>
  </g>
</svg>`;

const master = await sharp(Buffer.from(plate)).png().toBuffer();
for (const size of [1024, 512, 192, 180]) {
  const name = size === 1024 ? "icon.png" : size === 180 ? "apple-touch-icon.png" : `icon-${size}.png`;
  await sharp(master).resize(size, size, { kernel: "lanczos3" }).png({ compressionLevel: 9 }).toFile(resolve(root, "public", name));
  console.log(`wrote public/${name}`);
}

// Desktop + Android base sets (Tauri reads the 1024 master).
await run(resolve(root, "node_modules/.bin/tauri"), ["icon", "public/icon.png"], { cwd: root });
console.log("wrote src-tauri/icons/**");

// The mascot disc on a transparent canvas, shared by the adaptive icon and both
// splash layers so the native handover matches the web BootSplash.
const discSvg = (canvas, radius) => `<svg xmlns="http://www.w3.org/2000/svg" width="${canvas}" height="${canvas}" viewBox="0 0 ${canvas} ${canvas}">
  <defs>
    <radialGradient id="disc" cx="50%" cy="35%" r="70%">
      <stop offset="0" stop-color="#FFFFFF"/>
      <stop offset="1" stop-color="#ECECEE"/>
    </radialGradient>
    <clipPath id="circle"><circle cx="${canvas / 2}" cy="${canvas / 2}" r="${radius}"/></clipPath>
  </defs>
  <circle cx="${canvas / 2}" cy="${canvas / 2}" r="${radius}" fill="url(#disc)"/>
  <g clip-path="url(#circle)">
    <image href="${blushData}" x="${canvas / 2 - radius * 0.96}" y="${canvas / 2 - radius * 0.9}" width="${radius * 1.92}" height="${radius * 1.92}" preserveAspectRatio="xMidYMid meet"/>
    ${faceSvg(canvas / 2 - radius * 0.96, canvas / 2 - radius * 0.9, radius * 1.92)}
  </g>
</svg>`;

const gradientBackground = `<?xml version="1.0" encoding="utf-8"?>
<shape xmlns:android="http://schemas.android.com/apk/res/android"
    android:shape="rectangle">
  <gradient
      android:angle="315"
      android:startColor="#1C1C21"
      android:endColor="#09090B"
      android:type="linear" />
</shape>
`;

const androidRes = resolve(root, "src-tauri/gen/android/app/src/main/res");
const densities = { mdpi: 1, hdpi: 1.5, xhdpi: 2, xxhdpi: 3, xxxhdpi: 4 };

if (existsSync(androidRes)) {
  for (const density of Object.keys(densities)) {
    await mkdir(resolve(androidRes, `mipmap-${density}`), { recursive: true });
    await cp(resolve(root, `src-tauri/icons/android/mipmap-${density}`), resolve(androidRes, `mipmap-${density}`), { recursive: true });
  }

  // Adaptive foreground: the mascot disc alone, centred in the 108dp mask.
  for (const [density, factor] of Object.entries(densities)) {
    const px = Math.round(108 * factor);
    const disc = await sharp(Buffer.from(discSvg(1024, 400))).resize(px, px, { kernel: "lanczos3" }).png().toBuffer();
    await sharp({
      create: { width: px, height: px, channels: 4, background: { r: 0, g: 0, b: 0, alpha: 0 } },
    })
      .composite([{ input: disc, gravity: "center" }])
      .png({ compressionLevel: 9 })
      .toFile(resolve(androidRes, `mipmap-${density}`, "ic_launcher_foreground.png"));
  }

  // Legacy launcher icons (ic_launcher.png, ic_launcher_round.png): also use
  // the mascot disc on the dark gradient plate so the app icon shows the
  // cream plush mascot, not an old "A" monogram.
  for (const [density, factor] of Object.entries(densities)) {
    const px = Math.round(48 * factor);
    const plate = await sharp(Buffer.from(discSvg(px, Math.round(px * 0.82)))).png().toBuffer();
    await sharp({
      create: { width: px, height: px, channels: 4, background: { r: 9, g: 9, b: 11, alpha: 255 } },
    })
      .composite([{ input: plate, gravity: "center" }])
      .png({ compressionLevel: 9 })
      .toFile(resolve(androidRes, `mipmap-${density}`, "ic_launcher.png"));
    await sharp({
      create: { width: px, height: px, channels: 4, background: { r: 9, g: 9, b: 11, alpha: 255 } },
    })
      .composite([{ input: plate, gravity: "center" }])
      .png({ compressionLevel: 9 })
      .toFile(resolve(androidRes, `mipmap-${density}`, "ic_launcher_round.png"));
  }

  await mkdir(resolve(androidRes, "mipmap-anydpi-v26"), { recursive: true });
  const adaptive = `<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
  <background android:drawable="@drawable/ic_launcher_background" />
  <foreground android:drawable="@mipmap/ic_launcher_foreground" />
</adaptive-icon>
`;
  for (const name of ["ic_launcher.xml", "ic_launcher_round.xml"]) {
    await writeFile(resolve(androidRes, "mipmap-anydpi-v26", name), adaptive);
  }
  await rm(resolve(androidRes, "values/ic_launcher_background.xml"), { force: true });
  await mkdir(resolve(androidRes, "drawable"), { recursive: true });
  await writeFile(resolve(androidRes, "drawable/ic_launcher_background.xml"), gradientBackground);

  // Splash art. Only the dark gradient paints here; the mascot, name and
  // loading bar come from the web BootSplash. Keeping the mascot out of the
  // native window stops Android from showing the splash twice in a row.
  for (const old of ["axo_splash_mascot.png", "axo_splash_icon.png", "axo_splash_mark.png"]) {
    await rm(resolve(androidRes, "drawable-nodpi", old), { force: true });
  }

  await writeFile(
    resolve(androidRes, "drawable/axo_splash.xml"),
    `<?xml version="1.0" encoding="utf-8"?>
<layer-list xmlns:android="http://schemas.android.com/apk/res/android">
  <item>
    <shape android:shape="rectangle">
      <gradient
          android:angle="270"
          android:startColor="#0C1319"
          android:centerColor="#08090B"
          android:endColor="#050506"
          android:type="linear" />
    </shape>
  </item>
</layer-list>
`,
  );
  await writeFile(
    resolve(androidRes, "drawable/axo_splash_blank.xml"),
    `<?xml version="1.0" encoding="utf-8"?>
<shape xmlns:android="http://schemas.android.com/apk/res/android" android:shape="rectangle">
  <solid android:color="#00000000" />
</shape>
`,
  );
  await writeFile(
    resolve(androidRes, "values-v31/themes.xml"),
    `<resources xmlns:tools="http://schemas.android.com/tools">
    <!-- Android 12+ draws a system splash before the first frame. Only the dark
         background shows here; the animated icon is blank, so the app's own
         BootSplash is the single splash the person sees. -->
    <style name="Theme.axo" parent="Theme.Material3.DayNight.NoActionBar">
        <item name="android:windowBackground">@drawable/axo_splash</item>
        <item name="android:statusBarColor">@color/axo_paper</item>
        <item name="android:navigationBarColor">@color/axo_paper</item>
        <item name="android:windowLightStatusBar">false</item>
        <item name="android:windowLightNavigationBar">false</item>
        <item name="android:windowSplashScreenBackground">@color/axo_splash_bg</item>
        <item name="android:windowSplashScreenAnimatedIcon">@drawable/axo_splash_blank</item>
        <item name="android:windowSplashScreenAnimationDuration">0</item>
    </style>
</resources>
`,
  );
  await writeFile(
    resolve(androidRes, "values/colors.xml"),
    `<?xml version="1.0" encoding="utf-8"?>
<resources>
    <color name="black">#FF000000</color>
    <color name="white">#FFFFFFFF</color>
    <color name="axo_paper">#FF09090B</color>
    <color name="axo_splash_bg">#FF09090B</color>
</resources>
`,
  );

  console.log("wrote launcher + splash art into src-tauri/gen/android/app/src/main/res");
}
