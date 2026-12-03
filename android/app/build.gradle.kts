import groovy.json.JsonSlurper

plugins {
    id("com.android.application")
}

val contract = JsonSlurper().parse(file("../../release.json")) as Map<*, *>
val androidContract = contract["android"] as Map<*, *>
val releaseVersionName = providers.gradleProperty("taishanVersionName").orNull
    ?: throw GradleException("taishanVersionName is required; run scripts/package-android.sh")
val releaseVersionCode = providers.gradleProperty("taishanVersionCode").orNull
    ?.toIntOrNull()
    ?: throw GradleException("taishanVersionCode is required; run scripts/package-android.sh")
val packageId = androidContract["package"] as String
val androidTargetSdk = (androidContract["target_sdk"] as Number).toInt()
val androidMinSdk = (androidContract["min_sdk"] as Number).toInt()

fun signingValue(name: String): String =
    System.getenv(name)?.takeIf { it.isNotBlank() }
        ?: throw GradleException("$name is required for a release APK")

dependencyLocking {
    lockAllConfigurations()
}

android {
    namespace = packageId
    compileSdk = androidTargetSdk

    defaultConfig {
        applicationId = packageId
        minSdk = androidMinSdk
        targetSdk = androidTargetSdk
        versionName = releaseVersionName
        versionCode = releaseVersionCode
        manifestPlaceholders["twaUrl"] = androidContract["host"] as String
    }

    signingConfigs {
        create("release") {
            storeFile = file(signingValue("TAISHAN_ANDROID_KEYSTORE"))
            storePassword = signingValue("TAISHAN_ANDROID_KEYSTORE_PASSWORD")
            keyAlias = signingValue("TAISHAN_ANDROID_KEY_ALIAS")
            keyPassword = signingValue("TAISHAN_ANDROID_KEY_PASSWORD")
            enableV1Signing = false
            enableV2Signing = true
            enableV3Signing = true
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            isDebuggable = false
            signingConfig = signingConfigs.getByName("release")
        }
    }

    lint {
        abortOnError = true
        checkReleaseBuilds = true
    }
}

dependencies {
    implementation("com.google.androidbrowserhelper:androidbrowserhelper:2.8.0")
}
