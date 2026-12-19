import org.gradle.api.tasks.Exec
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.ktlint)
    alias(libs.plugins.roborazzi)
}

val repositoryRoot = rootProject.projectDir.parentFile
val androidMinSdk = 30

/** The product flavours, each with its own Rust build; see `productFlavors`. */
val brands = listOf("proton", "axion")
fun rustJniDir(brand: String) = layout.buildDirectory.dir("generated/$brand/jniLibs")
fun uniffiSourceDir(brand: String) = layout.buildDirectory.dir("generated/$brand/source/uniffi")
/** Cargo features of a flavour's Rust library: none for Proton. */
fun rustFeatures(brand: String) = if (brand == "axion") listOf("--features", "axion") else emptyList()
/** Each flavour builds in its own target directory, so neither rebuilds the other's. */
fun hostTargetDir(brand: String) = repositoryRoot.resolve(if (brand == "proton") "target" else "target/host-$brand")
fun hostRustLibrary(brand: String) = hostTargetDir(brand).resolve("debug/${System.mapLibraryName("pstr_android")}")
val workspaceVersion = Regex("""(?m)^version\s*=\s*\"([^\"]+)\"""")
    .find(repositoryRoot.resolve("Cargo.toml").readText())
    ?.groupValues?.get(1)
    ?: error("workspace version is missing from Cargo.toml")

fun semverVersionCode(version: String): Int {
    val match = Regex("""^(\d+)\.(\d+)\.(\d+)(?:[-+][0-9A-Za-z.-]+)?$""").matchEntire(version)
        ?: error("Android version must start with major.minor.patch: $version")
    val (major, minor, patch) = match.destructured.toList().take(3).map(String::toLong)
    require(minor in 0..999 && patch in 0..999) { "minor and patch must fit three digits" }
    val code = major * 1_000_000 + minor * 1_000 + patch
    require(code in 1..2_100_000_000) { "semantic version is outside Android's version-code range" }
    return code.toInt()
}

// The visible Android version is the workspace/release-tag version. Only the
// monotonically increasing Play version code may be overridden by release CI.
val releaseVersionName = workspaceVersion
val versionCodeOverride = providers.environmentVariable("ANDROID_VERSION_CODE").orNull
val releaseVersionCode = versionCodeOverride?.toIntOrNull()
    ?: if (versionCodeOverride == null) semverVersionCode(releaseVersionName)
    else error("ANDROID_VERSION_CODE must be an integer")
require(releaseVersionCode in 1..2_100_000_000) { "ANDROID_VERSION_CODE must be a positive Play-compatible integer" }

tasks.register("printAndroidVersion") {
    group = "help"
    description = "Prints the resolved Android version name and code for release validation."
    doLast {
        println("versionName=$releaseVersionName")
        println("versionCode=$releaseVersionCode")
    }
}

android {
    namespace = "io.narl.protonstream"
    compileSdk = 36
    buildToolsVersion = "37.0.0"
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "io.narl.protonstream"
        minSdk = androidMinSdk
        targetSdk = 36
        versionCode = releaseVersionCode
        versionName = releaseVersionName
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"

        ndk {
            // Many Android TVs run a 32-bit userspace on a 64-bit SoC, and the
            // package installer calls an APK without armeabi-v7a "not
            // compatible" there.
            abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64")
        }
        externalNativeBuild {
            cmake {
                arguments += "-DPSTR_MPV_ROOT=${layout.buildDirectory.dir("generated/mpv").get().asFile.absolutePath}"
                cppFlags += listOf("-std=c++20")
            }
        }
    }

    // Two products from one tree. `proton` is Proton Stream as it always was:
    // Proton's servers only, with no Axion code in its Rust library. `axion`
    // is Axion Stream, its own app next to it: the same app plus an account on
    // a self-hosted Axion server, with its own name, icon and data. Each has
    // its own Rust build (`brands` below), so what one ships the other lacks.
    flavorDimensions += "brand"
    productFlavors {
        create("proton") {
            dimension = "brand"
        }
        create("axion") {
            dimension = "brand"
            applicationIdSuffix = ".axion"
        }
    }
    productFlavors.configureEach {
        externalNativeBuild {
            cmake {
                arguments += "-DPSTR_RUST_JNI_ROOT=${rustJniDir(name).get().asFile.absolutePath}"
            }
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    sourceSets.named("main") {
        jniLibs.srcDir(layout.buildDirectory.dir("generated/mpv/jniLibs"))
    }
    for (brand in brands) {
        sourceSets.named(brand) {
            java.srcDir(uniffiSourceDir(brand))
            jniLibs.srcDir(rustJniDir(brand))
        }
    }

    externalNativeBuild {
        cmake {
            path = file("src/main/cpp/CMakeLists.txt")
            version = "3.22.1"
        }
    }

    val releaseStore = System.getenv("ANDROID_RELEASE_STORE_FILE")
    if (releaseStore != null) {
        signingConfigs.create("release") {
            storeFile = file(releaseStore)
            storePassword = System.getenv("ANDROID_RELEASE_STORE_PASSWORD")
            keyAlias = System.getenv("ANDROID_RELEASE_KEY_ALIAS")
            keyPassword = System.getenv("ANDROID_RELEASE_KEY_PASSWORD")
        }
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
            versionNameSuffix = "-debug"
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            if (releaseStore != null) signingConfig = signingConfigs.getByName("release")
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
                // Applied to the shipping APK on purpose; the file explains the
                // trade-off and what each keep is repairing.
                "proguard-instrumentation.pro",
            )
            testProguardFiles("proguard-test-rules.pro")
        }
    }

    // The minified path is what ships, and R8 breaks reflective UniFFI/JNA
    // surfaces in ways no debug run can see. Set this to `release` to run
    // connectedAndroidTest against it on a device or emulator; no workflow
    // runs instrumented tests yet, and the default keeps local builds fast.
    testBuildType = providers.environmentVariable("ANDROID_TEST_BUILD_TYPE").orNull ?: "debug"

    lint {
        warningsAsErrors = true
        abortOnError = true
        checkDependencies = true
        // The baseline records what was already here when the gate went in, so
        // anything *new* fails. It is not a permanent exemption: every entry in
        // it maps to an open bug in docs/BUGS.md (the SharedPreferences
        // `commit()` calls are B20, the PiP one is B40), and the file should get
        // shorter as those land. Regenerate with `gradlew updateLintBaseline`
        // after a fix, and never to make an unrelated failure go away.
        baseline = file("lint-baseline.xml")
        // Generated UniFFI bindings are not ours to fix.
        disable += setOf("UnusedIds")
        // Dependency freshness is not a defect, and as errors these break the
        // gate whenever someone else cuts a release. Upgrades are a deliberate
        // act with their own verification; `gradlew lintProtonDebug -Dlint...` or a
        // dependency bot is the right place to surface them, not CI.
        informational += setOf(
            "GradleDependency",
            "NewerVersionAvailable",
            "AndroidGradlePluginVersion",
            // The same for the platform: raising targetSdk opts into new
            // behaviour and needs its own pass on a device.
            "OldTargetApi",
        )
        sarifReport = true
    }

    testOptions {
        unitTests {
            isIncludeAndroidResources = true
            isReturnDefaultValues = true
        }
    }

    packaging {
        jniLibs.useLegacyPackaging = false
        resources.excludes += setOf("/META-INF/{AL2.0,LGPL2.1}")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_17)
    }
}

val buildLibmpvAndroid by tasks.registering(Exec::class) {
    group = "native"
    description = "Builds the pinned GPL libmpv and stages every Android ABI."
    workingDir(repositoryRoot)
    commandLine("bash", repositoryRoot.resolve("scripts/build-libmpv-android.sh").absolutePath)
    // No declared outputs: the script's STAMP is the up-to-date check. Gradle
    // deletes the declared outputs of a task it has no history for, which on a
    // fresh CI checkout threw away the tree just restored from the cache and
    // rebuilt libmpv from source on every run.
}

// Everything cargo reads: the crates, and the workspace manifest, lockfile,
// cargo config and patched crates, so a dependency bump or patch rebuilds too.
val rustSources =
    fileTree(repositoryRoot.resolve("crates")) { include("**/*.rs", "**/Cargo.toml") } +
        fileTree(repositoryRoot.resolve("vendor")) { include("**/*.rs", "**/Cargo.toml") } +
        files(
            repositoryRoot.resolve("Cargo.toml"),
            repositoryRoot.resolve("Cargo.lock"),
            repositoryRoot.resolve(".cargo/config.toml"),
        )

/** Per flavour: the host library for binding generation, the bindings, and every ABI. */
class RustTasks(val bindings: TaskProvider<Exec>, val android: TaskProvider<Exec>)

val rustTasks = brands.associateWith { brand ->
    val title = brand.replaceFirstChar(Char::uppercase)
    val hostLibrary = hostRustLibrary(brand)
    val buildRustHost = tasks.register<Exec>("buildRustHost$title") {
        group = "rust"
        description = "Builds the $brand host cdylib used by UniFFI binding generation."
        workingDir(repositoryRoot)
        commandLine(listOf("cargo", "build", "-p", "pstr-android", "--lib") + rustFeatures(brand))
        environment("CARGO_TARGET_DIR", hostTargetDir(brand).absolutePath)
        inputs.files(rustSources)
        outputs.file(hostLibrary)
    }
    val bindings = tasks.register<Exec>("generateUniFfiBindings$title") {
        group = "rust"
        description = "Generates the $brand flavour's Kotlin bindings from its pstr-android cdylib."
        dependsOn(buildRustHost)
        workingDir(repositoryRoot)
        val out = uniffiSourceDir(brand).get().asFile
        doFirst {
            // A binding the library no longer exports must not linger.
            out.deleteRecursively()
            out.mkdirs()
        }
        commandLine(
            "cargo", "run", "-p", "pstr-android", "--features", "bindgen", "--bin", "uniffi-bindgen", "--", "generate",
            "--library", hostLibrary.absolutePath,
            "--language", "kotlin",
            "--no-format",
            "--out-dir", out.absolutePath,
        )
        inputs.file(hostLibrary)
        outputs.dir(out)
    }
    val android = tasks.register<Exec>("buildRustAndroid$title") {
        group = "rust"
        description = "Builds the $brand flavour's pstr-android for every supported ABI with cargo-ndk."
        workingDir(repositoryRoot)
        val out = rustJniDir(brand).get().asFile
        doFirst { out.mkdirs() }
        commandLine(
            listOf(
                "cargo", "ndk",
                "--target", "arm64-v8a",
                "--target", "armeabi-v7a",
                "--target", "x86_64",
                "--platform", androidMinSdk.toString(),
                "--output-dir", out.absolutePath,
                "build", "--release", "-p", "pstr-android", "--lib",
            ) + rustFeatures(brand),
        )
        val targetDir = if (brand == "proton") "target/android" else "target/android-$brand"
        environment("CARGO_TARGET_DIR", repositoryRoot.resolve(targetDir).absolutePath)
        inputs.property("androidMinSdk", androidMinSdk)
        inputs.files(rustSources)
        outputs.dir(out)
    }
    RustTasks(bindings, android)
}

/** The flavour a variant task belongs to, from its name; null for one of neither. */
fun brandOf(taskName: String): String? =
    brands.firstOrNull { taskName.contains(it.replaceFirstChar(Char::uppercase)) }

// A variant's bindings come before anything of it compiles; its libraries for
// every ABI only before they are linked against or packaged, so compiling one
// flavour's Kotlin needs no cargo-ndk.
tasks.configureEach {
    val brand = brandOf(name)
    val wanted = if (brand != null) listOf(brand) else brands
    when {
        Regex("""^pre\w*Build$""").matches(name) -> {
            dependsOn(buildLibmpvAndroid)
            for (it in wanted) dependsOn(rustTasks.getValue(it).bindings)
        }
        name.contains("CMake", ignoreCase = true) ||
            name.contains("JniLibFolders") ||
            name.contains("NativeLibs") -> {
            dependsOn(buildLibmpvAndroid)
            for (it in wanted) dependsOn(rustTasks.getValue(it).android)
        }
    }
}

dependencies {
    implementation(libs.androidx.core)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.navigation.compose)
    implementation(libs.androidx.work.runtime)
    implementation(libs.jna) { artifact { type = "aar" } }

    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.ui.tooling.preview)
    implementation(libs.androidx.compose.runtime.livedata)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.compose.material.icons.extended)
    implementation(libs.androidx.compose.material3.adaptive)
    implementation(libs.androidx.compose.material3.navigation.suite)
    // The television's own UI (`ui/tv`): cards, buttons and a drawer made for a D-pad.
    implementation(libs.androidx.tv.material)
    debugImplementation(libs.androidx.compose.ui.tooling)

    testImplementation(libs.junit)
    testImplementation(libs.robolectric)
    testImplementation(libs.androidx.test.core)
    testImplementation(libs.androidx.work.testing)
    testImplementation(platform(libs.androidx.compose.bom))
    testImplementation(libs.androidx.compose.ui.test.junit4)
    testImplementation(libs.roborazzi)
    testImplementation(libs.roborazzi.compose)
    testImplementation(libs.roborazzi.junit.rule)

    androidTestImplementation(libs.androidx.test.junit)
    androidTestImplementation(libs.androidx.test.core)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.androidx.work.testing)
    androidTestImplementation(platform(libs.androidx.compose.bom))
    androidTestImplementation(libs.androidx.compose.ui.test.junit4)
    debugImplementation(libs.androidx.compose.ui.test.manifest)
}

// Robolectric fetches its Android runtime from Maven Central by itself, while the
// tests run and outside Gradle, so one dropped download fails every Robolectric
// test with an IOException in MavenArtifactFetcher. Gradle fetches it instead,
// with its retries and its cache, and the tests run offline against that copy.
val robolectricRuntime: Configuration by configurations.creating {
    isTransitive = false
}

dependencies {
    robolectricRuntime(libs.robolectric.android.all)
}

val robolectricJarDir = layout.buildDirectory.dir("robolectric")
val stageRobolectricRuntime by tasks.registering(Sync::class) {
    from(robolectricRuntime)
    into(robolectricJarDir)
}

// A directory already holding the runtime jar, which CI keeps in a cache of its
// own: Maven Central answers a burst of CI downloads of a 150 MB jar with 429,
// and Gradle's cache of it is evicted with everything else in the Gradle home.
val providedRobolectricDir: String? = providers.environmentVariable("PSTR_ROBOLECTRIC_DIR").orNull

tasks.withType<Test>().configureEach {
    systemProperty("robolectric.offline", "true")
    if (providedRobolectricDir != null) {
        systemProperty("robolectric.dependency.dir", providedRobolectricDir)
    } else {
        inputs.files(stageRobolectricRuntime)
        systemProperty("robolectric.dependency.dir", robolectricJarDir.get().asFile.absolutePath)
    }
}

ktlint {
    version.set("1.5.0")
    android.set(true)
    ignoreFailures.set(false)
    filter {
        // UniFFI writes these; they are regenerated on every build.
        exclude { it.file.path.contains("${File.separator}generated${File.separator}") }
        // Vendored from rustls-platform-verifier. Restyling it would make the
        // next sync with upstream a merge conflict for no benefit.
        exclude { it.file.path.contains("${File.separator}org${File.separator}rustls${File.separator}") }
    }
}

// Screenshot baselines live beside the tests that draw them, so a change to how
// a screen looks shows up in review as a changed image. `recordRoborazziProtonDebug`
// rewrites them; `verifyRoborazziProtonDebug` fails on any difference.
roborazzi {
    outputDir.set(file("src/test/screenshots"))
}

// The generated UniFFI directory is a main source dir, so ktlint reads it even
// though the filter above drops every file in it. Without this, Gradle refuses
// the build for an undeclared dependency between the two tasks.
tasks.matching { it.name.startsWith("runKtlintCheckOver") || it.name.startsWith("runKtlintFormatOver") }
    .configureEach {
        val brand = brandOf(name)
        for (it in if (brand != null) listOf(brand) else brands) dependsOn(rustTasks.getValue(it).bindings)
    }
