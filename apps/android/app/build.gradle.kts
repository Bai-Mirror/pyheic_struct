import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// The Rust bridge (jni/) is built outside Gradle's own tooling, by jni/build.sh with the NDK.
val rustJniLibs = layout.buildDirectory.dir("rustJniLibs")
val buildRust = tasks.register<Exec>("buildRust") {
    val jni = rootProject.layout.projectDirectory.dir("jni")
    inputs.files(fileTree(jni) { include("src/**", "Cargo.toml", "Cargo.lock", "build.sh") })
    inputs.files(fileTree(rootProject.layout.projectDirectory.dir("../../core")) { include("crates/**/src/**", "crates/**/Cargo.toml", "Cargo.toml", "Cargo.lock") })
    outputs.dir(rustJniLibs)
    commandLine("sh", jni.file("build.sh").asFile.path, rustJniLibs.get().asFile.path)
}

// Release signing comes from outside the repository, if at all: the environment, or a properties file (by default
// ~/.stillmoves/signing.properties, or the path in STILLMOVES_SIGNING) with storeFile, storePassword, keyAlias and
// keyPassword. Without it the release APKs are unsigned, to be signed elsewhere.
val signing: Map<String, String> = run {
    val names = mapOf("storeFile" to "STILLMOVES_KEYSTORE", "storePassword" to "STILLMOVES_KEYSTORE_PASSWORD",
        "keyAlias" to "STILLMOVES_KEY_ALIAS", "keyPassword" to "STILLMOVES_KEY_PASSWORD")
    val path = providers.environmentVariable("STILLMOVES_SIGNING").orNull ?: "${System.getProperty("user.home")}/.stillmoves/signing.properties"
    val file = Properties().apply { File(path).takeIf { it.isFile }?.inputStream()?.use { load(it) } }
    val found = names.mapNotNull { (key, env) -> (providers.environmentVariable(env).orNull ?: file.getProperty(key))?.let { key to it } }.toMap()
    if (found.isNotEmpty() && found.size < names.size) throw GradleException("release signing is incomplete: missing ${names.keys - found.keys}")
    found
}

android {
    namespace = "com.dmwf994.stillmoves"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.dmwf994.stillmoves"
        minSdk = 29
        targetSdk = 36
        versionCode = 1
        versionName = "1.0.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    androidResources { localeFilters += listOf("en", "zh") }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    sourceSets.getByName("main").jniLibs.directories.add(rustJniLibs.get().asFile.path)

    splits {
        abi {
            isEnable = true
            reset()
            include("arm64-v8a", "x86_64")
            isUniversalApk = false
        }
    }

    signingConfigs {
        if (signing.isNotEmpty()) create("release") {
            storeFile = file(signing.getValue("storeFile"))
            storePassword = signing.getValue("storePassword")
            keyAlias = signing.getValue("keyAlias")
            keyPassword = signing.getValue("keyPassword")
        }
    }

    buildTypes {
        release {
            signingConfig = signingConfigs.findByName("release")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        jniLibs.useLegacyPackaging = false
    }

    lint {
        abortOnError = true
        warningsAsErrors = false
        checkDependencies = false
    }

    testOptions {
        unitTests.isReturnDefaultValues = true
        unitTests.isIncludeAndroidResources = false
    }
}

// The native libraries must exist before they are merged into any variant.
tasks.matching { it.name.startsWith("merge") && it.name.endsWith("JniLibFolders") }.configureEach { dependsOn(buildRust) }

dependencies {
    implementation(platform("androidx.compose:compose-bom:2025.10.01"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.9.4")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.9.4")
    implementation("androidx.core:core-ktx:1.17.0")

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20250517")

    androidTestImplementation(platform("androidx.compose:compose-bom:2025.10.01"))
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test:rules:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test.espresso:espresso-intents:3.7.0")
    androidTestImplementation("androidx.test.uiautomator:uiautomator:2.3.0")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
}
