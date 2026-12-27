package app.minhawebcam.rede

import android.annotation.SuppressLint
import java.io.Closeable
import java.io.DataInputStream
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Socket
import java.nio.ByteBuffer
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.X509TrustManager
import org.json.JSONObject

private const val TAMANHO_MAXIMO = 65_536
private const val PRAZO_MS = 3000

/**
 * So aceita o certificado cuja impressao digital veio no QR Code. E mais
 * rigoroso que o normal: nenhum outro certificado vale, nem os "oficiais".
 */
@SuppressLint("CustomX509TrustManager")
private class SoEsteCertificado(private val impressao: String) : X509TrustManager {
    override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?) {
        val certificado = chain?.firstOrNull() ?: throw CertificateException("sem certificado")
        val recebida = MessageDigest.getInstance("SHA-256")
            .digest(certificado.encoded)
            .joinToString("") { "%02x".format(it) }
        if (recebida != impressao) throw CertificateException("certificado desconhecido")
    }

    override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?) =
        throw CertificateException("nao usado")

    override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
}

/** Canal de controle: TLS 1.3 com mensagens JSON (protocol/README.md, secao 3). */
class Canal private constructor(private val socket: SSLSocket) : Closeable {
    private val entrada = DataInputStream(socket.inputStream)

    /** Envia uma mensagem e espera a resposta. */
    fun pedir(mensagem: JSONObject): JSONObject {
        val corpo = mensagem.toString().toByteArray()
        val pacote = ByteBuffer.allocate(4 + corpo.size).putInt(corpo.size).put(corpo).array()
        socket.outputStream.write(pacote)
        socket.outputStream.flush()

        // O tamanho e conferido antes de reservar memoria.
        val tamanho = entrada.readInt()
        if (tamanho !in 1..TAMANHO_MAXIMO) throw IOException("tamanho invalido")
        val resposta = ByteArray(tamanho)
        entrada.readFully(resposta)
        return JSONObject(String(resposta, Charsets.UTF_8))
    }

    override fun close() = socket.close()

    companion object {
        /** Conecta, confere o certificado e faz a apresentacao (`hello`). */
        fun abrir(ip: String, porta: Int, impressao: String): Canal {
            val contexto = SSLContext.getInstance("TLSv1.3")
            contexto.init(null, arrayOf(SoEsteCertificado(impressao)), null)
            val simples = Socket()
            try {
                simples.connect(InetSocketAddress(ip, porta), PRAZO_MS)
                simples.soTimeout = PRAZO_MS
                val seguro = contexto.socketFactory
                    .createSocket(simples, "minhawebcam.local", porta, true) as SSLSocket
                seguro.enabledProtocols = arrayOf("TLSv1.3")
                seguro.startHandshake()
                val canal = Canal(seguro)
                val ola = canal.pedir(JSONObject().put("type", "hello").put("v", 1))
                if (ola.optString("type") != "hello") throw IOException("resposta inesperada")
                return canal
            } catch (e: Exception) {
                simples.close()
                throw e
            }
        }
    }
}
