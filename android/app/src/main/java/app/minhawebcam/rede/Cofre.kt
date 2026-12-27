package app.minhawebcam.rede

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.Log
import androidx.core.content.edit
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

private const val NOME_DA_CHAVE = "minhawebcam-credencial"
private const val ALGORITMO = "AES/GCM/NoPadding"

/** O que o celular guarda para voltar ao mesmo PC sem parear de novo. */
data class PcSalvo(
    val enderecos: List<String>,
    val porta: Int,
    val impressao: String,
    val aparelho: String,
    val senha: String,
)

/**
 * Guarda o PC pareado. A senha e cifrada com uma chave do Android Keystore,
 * que nao pode ser copiada para fora do aparelho.
 */
class Cofre(context: Context) {
    private val dados = context.getSharedPreferences("pc-pareado", Context.MODE_PRIVATE)

    private fun chave(): SecretKey {
        val armazem = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (armazem.getKey(NOME_DA_CHAVE, null) as? SecretKey)?.let { return it }
        val gerador =
            KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gerador.init(
            KeyGenParameterSpec.Builder(
                NOME_DA_CHAVE,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build(),
        )
        return gerador.generateKey()
    }

    fun salvar(pc: PcSalvo) {
        val cifra = Cipher.getInstance(ALGORITMO)
        cifra.init(Cipher.ENCRYPT_MODE, chave())
        val cifrada = cifra.doFinal(pc.senha.toByteArray())
        dados.edit {
            putString("enderecos", pc.enderecos.joinToString(","))
            putInt("porta", pc.porta)
            putString("impressao", pc.impressao)
            putString("aparelho", pc.aparelho)
            putString("iv", Base64.encodeToString(cifra.iv, Base64.NO_WRAP))
            putString("senha", Base64.encodeToString(cifrada, Base64.NO_WRAP))
        }
    }

    fun ler(): PcSalvo? {
        return try {
            val cifrada = dados.getString("senha", null) ?: return null
            val iv = dados.getString("iv", null) ?: return null
            val cifra = Cipher.getInstance(ALGORITMO)
            cifra.init(
                Cipher.DECRYPT_MODE,
                chave(),
                GCMParameterSpec(128, Base64.decode(iv, Base64.NO_WRAP)),
            )
            PcSalvo(
                enderecos = dados.getString("enderecos", "").orEmpty().split(','),
                porta = dados.getInt("porta", 0),
                impressao = dados.getString("impressao", "").orEmpty(),
                aparelho = dados.getString("aparelho", "").orEmpty(),
                senha = String(cifra.doFinal(Base64.decode(cifrada, Base64.NO_WRAP))),
            )
        } catch (e: Exception) {
            Log.w("MinhaWebcam", "Credencial ilegivel, sera preciso parear de novo", e)
            esquecer()
            null
        }
    }

    fun esquecer() = dados.edit { clear() }
}
