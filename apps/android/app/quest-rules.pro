# Spatial SDK находит свои классы по имени — из родного кода и отражением, а системы и расширения различает по классу.
# Правил, которые идут с ним, не хватает: R8 склеивал системы, и зал падал при открытии.
# Поэтому библиотеку не трогаем целиком, у своих наследников её классов — не склеиваем и не переименовываем
-keep class com.meta.** { *; }
-keep class * extends com.meta.spatial.core.SystemBase { *; }
-keep class * extends com.meta.spatial.core.ComponentBase { *; }
-keep class * implements com.meta.spatial.core.SpatialFeature { *; }
-dontwarn kotlinx.parcelize.Parcelize
