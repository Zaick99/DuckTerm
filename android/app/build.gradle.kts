plugins { id("com.android.application") }

// Una versione sola, quella di Cargo.toml: 1.2.3 diventa il codice 10203.
val ver = Regex("(?m)^version = \"([^\"]+)\"").find(rootDir.resolve("../Cargo.toml").readText())!!.groupValues[1]
val keystore: String? = System.getenv("ANDROID_KEYSTORE")

android {
    namespace = "net.zaick.duckterm"
    compileSdk = 35
    defaultConfig {
        applicationId = "net.zaick.duckterm"
        minSdk = 26
        targetSdk = 35
        versionName = ver
        versionCode = ver.split(".").fold(0) { n, p -> n * 100 + p.toInt() }
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }
    signingConfigs {
        if (keystore != null) create("release") {
            storeFile = file(keystore)
            storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
            keyAlias = System.getenv("ANDROID_KEY_ALIAS")
            keyPassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("release")
        }
    }
    lint { checkReleaseBuilds = false }
}
