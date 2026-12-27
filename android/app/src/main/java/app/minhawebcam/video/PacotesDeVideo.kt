package app.minhawebcam.video

import java.nio.ByteBuffer
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

private const val TAMANHO_CABECALHO = 36
private const val TAMANHO_ETIQUETA = 16
private const val DATAGRAMA_MAXIMO = 1200
private const val DADOS_MAXIMOS = DATAGRAMA_MAXIMO - TAMANHO_CABECALHO - TAMANHO_ETIQUETA
private const val FRAGMENTOS_MAXIMOS = 2048
private const val VERSAO: Byte = 1
private const val TIPO_VIDEO: Byte = 1
private const val FLAG_KEYFRAME: Byte = 1

/**
 * Divide um quadro em datagramas cifrados com AES-256-GCM
 * (`protocol/README.md`, secao 5). Faz o mesmo que `pc/midia/src/emissor.rs`.
 *
 * Use um por `start_stream`, sempre com uma chave nova, e em uma thread so.
 */
class PacotesDeVideo(chave: ByteArray, private val sessao: Int) {
    private val chaveAes: SecretKeySpec
    private val cifra = Cipher.getInstance("AES/GCM/NoPadding")
    private var sequencia = 0L
    private var quadro = 0

    init {
        require(chave.size == 32) { "a chave precisa ter 32 bytes" }
        chaveAes = SecretKeySpec(chave, "AES")
    }

    /** Devolve `null` se o quadro for vazio ou grande demais. */
    fun dividir(dados: ByteArray, keyframe: Boolean, tempoUs: Long): List<ByteArray>? {
        val total = (dados.size + DADOS_MAXIMOS - 1) / DADOS_MAXIMOS
        if (total == 0 || total > FRAGMENTOS_MAXIMOS) return null

        val pacotes = List(total) { indice ->
            val inicio = indice * DADOS_MAXIMOS
            val tamanho = minOf(DADOS_MAXIMOS, dados.size - inicio)
            val pacote = ByteArray(TAMANHO_CABECALHO + tamanho + TAMANHO_ETIQUETA)

            // ByteBuffer escreve em big-endian, como o protocolo pede.
            ByteBuffer.wrap(pacote)
                .put(VERSAO)
                .put(TIPO_VIDEO)
                .put(if (keyframe) FLAG_KEYFRAME else 0)
                .put(0)
                .putInt(sessao)
                .putLong(sequencia)
                .putLong(tempoUs)
                .putInt(quadro)
                .putShort(indice.toShort())
                .putShort(total.toShort())
                .putShort(tamanho.toShort())
                .putShort(0)

            // Nonce: 4 bytes zero e a sequencia, que nunca se repete.
            val nonce = ByteBuffer.allocate(12).putInt(0).putLong(sequencia).array()
            cifra.init(Cipher.ENCRYPT_MODE, chaveAes, GCMParameterSpec(128, nonce))
            cifra.updateAAD(pacote, 0, TAMANHO_CABECALHO)
            cifra.doFinal(dados, inicio, tamanho, pacote, TAMANHO_CABECALHO)
            sequencia++
            pacote
        }
        quadro++
        return pacotes
    }
}
