package rest.daly.cinema.app

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.core.content.edit
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Вход на устройстве: по записи на адрес сервера, зашифрован ключом из хранилища Android и в резервные копии не попадает */
class Vault(context: Context) {
    private val prefs = context.getSharedPreferences("vault", Context.MODE_PRIVATE)
    private val name = "daly.cinema.token"

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(name, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(KeyGenParameterSpec.Builder(name, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT).setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
            generateKey()
        }
    }
    /** Ключ пропал вместе с настройками защиты устройства — просим войти заново, а не падаем */
    fun read(account: String): String? = runCatching {
        val raw = Base64.decode(prefs.getString(account, null) ?: return null, Base64.NO_WRAP)
        Cipher.getInstance("AES/GCM/NoPadding").run { init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, raw, 0, 12)); String(doFinal(raw, 12, raw.size - 12)) }
    }.getOrNull()
    fun write(value: String?, account: String) {
        if (value == null) return prefs.edit { remove(account) }
        val raw = Cipher.getInstance("AES/GCM/NoPadding").run { init(Cipher.ENCRYPT_MODE, key()); iv + doFinal(value.toByteArray()) }
        prefs.edit { putString(account, Base64.encodeToString(raw, Base64.NO_WRAP)) }
    }
}
