package rest.daly.cinema

import android.app.Application
import android.os.Build
import coil3.ImageLoader
import coil3.PlatformContext
import coil3.SingletonImageLoader
import coil3.disk.DiskCache
import coil3.gif.AnimatedImageDecoder
import coil3.gif.GifDecoder
import coil3.memory.MemoryCache
import coil3.network.okhttp.OkHttpNetworkFetcherFactory
import okio.Path.Companion.toOkioPath
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.Crashes
import rest.daly.cinema.core.Api
import rest.daly.cinema.ui.Metrics

class App : Application(), SingletonImageLoader.Factory {
    lateinit var model: AppModel
        private set
    override fun onCreate() {
        super.onCreate()
        val crashes = Crashes(this).also { it.watch() }
        Metrics.detect(this)
        model = AppModel(this, crashes)
    }
    override fun newImageLoader(context: PlatformContext): ImageLoader = ImageLoader.Builder(context)
        .components { add(OkHttpNetworkFetcherFactory(callFactory = { Api.client })); add(if (Build.VERSION.SDK_INT >= 28) AnimatedImageDecoder.Factory() else GifDecoder.Factory()) }
        .memoryCache { MemoryCache.Builder().maxSizePercent(context, 0.2).build() }
        .diskCache { DiskCache.Builder().directory(cacheDir.resolve("pictures").toOkioPath()).maxSizeBytes(400L shl 20).build() }.build()
}
