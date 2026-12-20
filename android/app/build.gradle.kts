plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

val rustJniDir = layout.buildDirectory.dir("rustJniLibs")

android {
    namespace = "com.coninote.app"
    compileSdk = 35
    ndkVersion = "27.2.12479018"

    defaultConfig {
        applicationId = "com.coninote.app"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"

        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
    }

    sourceSets["main"].jniLibs.srcDir(rustJniDir)

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
}

val rustAbiTargets = mapOf(
    "arm64-v8a" to Pair("aarch64-linux-android", "aarch64-linux-android26-clang.cmd"),
    "x86_64" to Pair("x86_64-linux-android", "x86_64-linux-android26-clang.cmd")
)

val buildRustJni by tasks.registering {
    group = "build"
    description = "Cross-compiles the Rust coninote-jni library for Android ABIs"
    val repoRoot = rootProject.projectDir.parentFile
    val outDir = rustJniDir.get().asFile
    val ndkDir = android.ndkDirectory
    inputs.file(File(repoRoot, "Cargo.toml"))
    inputs.file(File(repoRoot, "Cargo.lock"))
    inputs.dir(File(repoRoot, "crates"))
    inputs.file(File(rootProject.projectDir, "app/build.gradle.kts"))
    outputs.dir(outDir)
    doLast {
        val osName = System.getProperty("os.name").lowercase()
        val hostTag = when {
            osName.contains("win") -> "windows-x86_64"
            osName.contains("mac") -> "darwin-x86_64"
            else -> "linux-x86_64"
        }
        val binDir = File(ndkDir, "toolchains/llvm/prebuilt/$hostTag/bin")
        val cargo = System.getenv("CARGO")
            ?: File(System.getProperty("user.home"), ".cargo/bin/cargo.exe").takeIf { it.exists() }?.absolutePath
            ?: File(System.getProperty("user.home"), ".cargo/bin/cargo").takeIf { it.exists() }?.absolutePath
            ?: "cargo"
        outDir.mkdirs()
        for ((abi, targetInfo) in rustAbiTargets) {
            val (triple, linkerName) = targetInfo
            val linker = File(binDir, linkerName)
            val envKey = "CARGO_TARGET_" + triple.uppercase().replace("-", "_") + "_LINKER"
            val pb = ProcessBuilder(cargo, "build", "--release", "-p", "coninote-jni", "--target", triple)
            pb.directory(repoRoot)
            pb.environment()[envKey] = linker.absolutePath
            pb.inheritIO()
            val code = pb.start().waitFor()
            if (code != 0) {
                throw GradleException("cargo build failed for $triple (exit code $code)")
            }
            val src = File(repoRoot, "target/$triple/release/libconinote_jni.so")
            val abiDir = File(outDir, abi)
            abiDir.mkdirs()
            src.copyTo(File(abiDir, "libconinote_jni.so"), overwrite = true)
        }
    }
}

tasks.named("preBuild") {
    dependsOn(buildRustJni)
}

dependencies {
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.recyclerview:recyclerview:1.1.0")
}
