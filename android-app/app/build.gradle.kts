plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// Names differ from the signing-config properties on purpose: inside the
// `create("release") { }` block an implicit receiver would shadow a local of
// the same name and the assignment would quietly store null.
val keystorePath: String? = System.getenv("AXO_KEYSTORE_PATH")
val keystorePassword: String = System.getenv("AXO_KEYSTORE_PASSWORD") ?: "axo-agent"
val keystoreAlias: String = System.getenv("AXO_KEY_ALIAS") ?: "axo"
val keystoreKeyPassword: String = System.getenv("AXO_KEY_PASSWORD") ?: keystorePassword

android {
    namespace = "dev.axo.agent"
    compileSdk = 34

    defaultConfig {
        applicationId = "dev.axo.agent"
        minSdk = 26
        targetSdk = 34
        versionCode = (System.getenv("AXO_VERSION_CODE") ?: "1").toInt()
        versionName = System.getenv("AXO_VERSION_NAME") ?: "0.1.0"
        ndk {
            abiFilters += "arm64-v8a"
        }
    }

    signingConfigs {
        create("release") {
            // CI generates or restores a keystore; without one the APK still
            // builds but will not install over an existing copy.
            if (keystorePath != null) {
                storeFile = file(keystorePath)
                storePassword = keystorePassword
                keyAlias = keystoreAlias
                keyPassword = keystoreKeyPassword
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            isShrinkResources = false
            signingConfig = if (keystorePath != null) signingConfigs.getByName("release") else null
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    // The Rust binary is shipped as libaxo.so so the package manager extracts
    // it into nativeLibraryDir with the executable bit already set.
    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
    }

    androidResources {
        noCompress += "toybox"
    }
}

dependencies {
    // The shell is a plain WebView; no AndroidX UI libraries are needed, which
    // keeps the APK small and the build free of extra downloads.
}
