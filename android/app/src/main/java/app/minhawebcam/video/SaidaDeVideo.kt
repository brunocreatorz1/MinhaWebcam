package app.minhawebcam.video

import android.util.Log
import java.io.Closeable
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetSocketAddress

/** Para onde vao os quadros durante uma sessao de `start_stream`. */
class DestinoDeVideo(ip: String, porta: Int, chave: ByteArray, sessao: Int) : Closeable {
    private val pacotes = PacotesDeVideo(chave, sessao)
    private val socket = DatagramSocket().apply { connect(InetSocketAddress(ip, porta)) }
    private var comecou = false

    /** Chamado somente pela thread do codificador. */
    fun enviar(dados: ByteArray, keyframe: Boolean, tempoUs: Long) {
        // O PC so consegue decodificar a partir de um keyframe.
        if (!comecou && !keyframe) return
        comecou = true
        try {
            pacotes.dividir(dados, keyframe, tempoUs)?.forEach {
                socket.send(DatagramPacket(it, it.size))
            }
        } catch (e: IOException) {
            // Rede caiu ou a sessao acabou: o quadro e descartado.
            Log.d("MinhaWebcam", "Quadro nao enviado", e)
        }
    }

    override fun close() = socket.close()
}

/** Liga a camera (que produz os quadros) a conexao (que diz o destino). */
object SaidaDeVideo {
    @Volatile
    private var atual: DestinoDeVideo? = null

    @Synchronized
    fun ligar(destino: DestinoDeVideo) {
        atual = destino
    }

    /** So desliga se ninguem ligou outro destino depois. */
    @Synchronized
    fun desligar(destino: DestinoDeVideo) {
        if (atual === destino) atual = null
    }

    fun enviar(dados: ByteArray, keyframe: Boolean, tempoUs: Long) {
        atual?.enviar(dados, keyframe, tempoUs)
    }
}
