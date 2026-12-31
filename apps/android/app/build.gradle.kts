import groovy.json.JsonSlurper
import java.time.Duration
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.util.Properties

plugins {
    alias(libs.plugins.android)
    alias(libs.plugins.compose)
    alias(libs.plugins.serialization)
}

// Словари — те же, что у приложений Apple: locales/<язык>/apps.json; рисунки для примерки и сети улучшения картинки — те же, что у сайта
abstract class CopyWords : DefaultTask() {
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val from: ConfigurableFileCollection
    @get:InputDirectory @get:PathSensitive(PathSensitivity.RELATIVE) abstract val stickers: DirectoryProperty
    @get:InputDirectory @get:PathSensitive(PathSensitivity.RELATIVE) abstract val nets: DirectoryProperty
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val genres: ConfigurableFileCollection
    @get:OutputDirectory abstract val into: DirectoryProperty
    @TaskAction fun copy() {
        val out = into.get().asFile.resolve("words").apply { deleteRecursively(); mkdirs() }
        from.forEach { it.copyTo(out.resolve("${it.parentFile.name}.json")) }
        stickers.get().asFile.copyRecursively(into.get().asFile.resolve("stickers"), true)
        nets.get().asFile.copyRecursively(into.get().asFile.resolve("upscale"), true)
        // Как сервер называет мультфильмы на всех языках: улучшение картинки — только у рисованного
        into.get().asFile.resolve("upscale/drawn.txt").writeText(genres.mapNotNull { ((JsonSlurper().parse(it) as Map<*, *>)["genre"] as? Map<*, *>)?.get("animation") as? String }.distinct().joinToString("\n"))
    }
}
abstract class CopySamples : DefaultTask() {
    @get:InputDirectory @get:PathSensitive(PathSensitivity.RELATIVE) abstract val from: DirectoryProperty
    @get:OutputDirectory abstract val into: DirectoryProperty
    @TaskAction fun copy() { from.get().asFile.copyRecursively(into.get().asFile.resolve("samples"), true) }
}
val copyWords = tasks.register<CopyWords>("copyWords") { from.from(fileTree(rootDir.resolve("../../locales")) { include("*/apps.json") }); genres.from(fileTree(rootDir.resolve("../../locales")) { include("*/server.json") }); stickers = rootDir.resolve("../web/public/stickers"); nets = rootDir.resolve("../web/public/upscale") }
androidComponents.onVariants { it.sources.assets?.addGeneratedSourceDirectory(copyWords, CopyWords::into) }
// Эталон для сверки сетей на устройстве — только в отладочной сборке: шаг `nets` в scripts/droid.py
val copySamples = tasks.register<CopySamples>("copySamples") { from = rootDir.resolve("../../tools/upscale/samples") }
androidComponents.onVariants(androidComponents.selector().withBuildType("debug")) { it.sources.assets?.addGeneratedSourceDirectory(copySamples, CopySamples::into) }

// Номер сборки — дата и время, как у приложений Apple. В versionCode такое число не влезает: туда идут минуты с 2020 года
val build = (findProperty("dc.build") as String?)?.toLong() ?: 0L
val buildMinutes = if (build == 0L) 1 else Duration.between(
    LocalDateTime.of(2020, 1, 1, 0, 0), LocalDateTime.parse(build.toString(), DateTimeFormatter.ofPattern("yyyyMMddHHmm")),
).toMinutes().toInt()
// Ключ выпуска лежит вне репозитория. Без него release собирается неподписанным
val keys = file(findProperty("dc.keys") ?: "${System.getProperty("user.home")}/.android/dalycinema-keystore.properties")
    .takeIf { it.exists() }?.let { f -> Properties().apply { f.inputStream().use(::load) } }

android {
    namespace = "rest.daly.cinema"
    compileSdk { version = release(37) { minorApiLevel = 2 } }
    defaultConfig {
        applicationId = "rest.daly.cinema"
        minSdk = 26
        targetSdk = 36
        versionCode = buildMinutes
        versionName = "1.3.0"
        buildConfigField("long", "BUILD", "${build}L")
        // Демо-сервер для экрана подключения; пустой — кнопки «Попробовать демо» нет: ./gradlew … -Pdc.demo=https://…
        buildConfigField("String", "DEMO_SERVER", "\"${findProperty("dc.demo") ?: ""}\"")
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }
    // Одно приложение, две сборки: телефон с планшетом и телевизором — и шлем Meta Quest, где к тому же окну добавлен кинозал (src/quest)
    flavorDimensions += "device"
    productFlavors {
        create("handset") { dimension = "device"; isDefault = true }
        // Horizon OS 69 — это Android 12L; библиотеки кинозала есть только для arm64
        create("quest") { dimension = "device"; minSdk = 32; proguardFile("quest-rules.pro"); ndk { abiFilters += "arm64-v8a" } }
    }
    // Приёмник проверок кинозала — в отладочной сборке и в пробной выпускной, но не в той, что раздают
    if (project.hasProperty("dc.trial")) sourceSets.maybeCreate("questRelease").apply { kotlin.directories += "src/questDebug/kotlin"; manifest.srcFile("src/questDebug/AndroidManifest.xml") }
    buildFeatures { compose = true; buildConfig = true }
    compileOptions { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }
    keys?.let { k -> signingConfigs.create("release") { storeFile = file(k.getProperty("storeFile")); storePassword = k.getProperty("storePassword"); keyAlias = k.getProperty("keyAlias"); keyPassword = k.getProperty("keyPassword") } }
    buildTypes {
        // -Pdc.trial — выпускная сборка на отладочной подписи: проверить её на устройстве поверх отладочной, не трогая ключ
        release { signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug").takeIf { project.hasProperty("dc.trial") }; isMinifyEnabled = true; isShrinkResources = true; proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro") }
    }
}
kotlin { jvmToolchain(21); compilerOptions { freeCompilerArgs.addAll("-Xwarning-level=RETURN_VALUE_NOT_USED:disabled", "-Xwarning-level=RETURN_VALUE_NOT_USED_COERCION:disabled"); jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17 } }

dependencies {
    implementation(project(":core"))
    implementation(platform(libs.compose.bom))
    implementation(libs.activity)
    implementation(libs.browser)
    implementation(libs.coil)
    implementation(libs.coil.gif)
    implementation(libs.coil.okhttp)
    implementation(libs.compose.foundation)
    implementation(libs.compose.material3)
    implementation(libs.compose.ui)
    implementation(libs.core.ktx)
    implementation(libs.coroutines)
    implementation(libs.lifecycle)
    implementation(libs.media3.exoplayer)
    implementation(libs.media3.hls)
    implementation(libs.media3.okhttp)
    implementation(libs.media3.session)
    implementation(libs.media3.ui)
    implementation(libs.nav3.runtime)
    implementation(libs.nav3.ui)
    implementation(libs.work)
    "questImplementation"(libs.spatial)
    "questImplementation"(libs.spatial.audio)
    "questImplementation"(libs.spatial.compose)
    "questImplementation"(libs.spatial.isdk)
    "questImplementation"(libs.spatial.toolkit)
    "questImplementation"(libs.spatial.vr)
    debugImplementation(libs.compose.tooling)
    androidTestImplementation(libs.androidx.junit)
    androidTestImplementation(libs.uiautomator)
}
