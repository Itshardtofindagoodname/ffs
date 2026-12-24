plugins {
    id("com.android.application")
}

// The version of ffs, so the two always match.
val version = Regex("(?m)^version = \"(\\d+)\\.(\\d+)\\.(\\d+)\"").find(rootDir.resolve("../Cargo.toml").readText())!!
val (major, minor, patch) = version.destructured

android {
    namespace = "dev.ffs.remote"
    compileSdk = 36

    defaultConfig {
        applicationId = "dev.ffs.remote"
        minSdk = 29
        targetSdk = 36
        versionCode = major.toInt() * 10000 + minor.toInt() * 100 + patch.toInt()
        versionName = "$major.$minor.$patch"
    }

    signingConfigs {
        // The key comes from the environment, and is never in the repository. Without it, the debug key signs.
        System.getenv("ANDROID_KEYSTORE")?.let { file ->
            create("release") {
                storeFile = file(file)
                storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("ANDROID_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
    }

    buildFeatures.buildConfig = true
    lint.warningsAsErrors = false

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

/** The fonts of ffs, and the licenses of all that is in the app. */
abstract class Shared : DefaultTask() {
    @get:InputFiles
    abstract val files: ConfigurableFileCollection

    @get:OutputDirectory
    abstract val into: DirectoryProperty

    @TaskAction
    fun copy() = files.forEach { it.copyTo(into.get().file(it.name).asFile, overwrite = true) }
}

val shared = tasks.register<Shared>("shared") {
    val root = rootDir.resolve("..")
    files.from(
        listOf("InstrumentSans-Medium.ttf", "InstrumentSans-SemiBold.ttf", "InstrumentSans-OFL.txt").map { root.resolve("assets/fonts/$it") },
        root.resolve("LICENSE"), rootDir.resolve("zxing-LICENSE.txt"),
    )
}

androidComponents.onVariants { variant ->
    variant.sources.assets?.addGeneratedSourceDirectory(shared, Shared::into)
}

dependencies {
    implementation("androidx.webkit:webkit:1.15.0")
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")
    testImplementation("junit:junit:4.13.2")
}
