package app.minhawebcam.rede

import android.os.Build
import android.os.SystemClock
import android.util.Log
import app.minhawebcam.video.DestinoDeVideo
import app.minhawebcam.video.SaidaDeVideo
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.withContext
import org.json.JSONObject

/** Como esta a ligacao com o PC. */
sealed interface Estado {
    data object SemPc : Estado
    data object Conectando : Estado
    data class Conectado(val ip: String, val atrasoMs: Long) : Estado
    data class Falha(val motivo: Motivo) : Estado
}

enum class Motivo { QR_INVALIDO, QR_VENCIDO, SEM_RESPOSTA, NAO_RECONHECIDO }

/**
 * Pareia, reconecta e mantem o sinal de vida com o PC. Se a rede cair,
 * tenta de novo sozinho.
 */
class Conector(private val cofre: Cofre) {
    private val estadoAtual = MutableStateFlow<Estado>(Estado.SemPc)
    val estado: StateFlow<Estado> = estadoAtual

    @Volatile
    private var linkPendente: LinkDePareamento? = null

    @Volatile
    private var esquecerPedido = false

    /** IPs vistos na busca: o PC pode ter mudado de endereco. */
    @Volatile
    var encontrados: List<String> = emptyList()

    fun lerQr(texto: String) {
        val link = LinkDePareamento.ler(texto)
        if (link == null) estadoAtual.value = Estado.Falha(Motivo.QR_INVALIDO)
        linkPendente = link
    }

    fun esquecer() {
        esquecerPedido = true
    }

    /** Roda enquanto o app estiver visivel; cancelar encerra a conexao. */
    suspend fun manter(): Unit = withContext(Dispatchers.IO) {
        while (true) {
            ensureActive()
            if (esquecerPedido) {
                esquecerPedido = false
                cofre.esquecer()
                estadoAtual.value = Estado.SemPc
            }
            try {
                val link = linkPendente
                if (link != null) {
                    linkPendente = null
                    parear(link)
                } else {
                    cofre.ler()?.let { reconectar(it) }
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.d("MinhaWebcam", "Conexao encerrada", e)
                estadoAtual.value = Estado.Falha(Motivo.SEM_RESPOSTA)
            }
            delay(1000)
        }
    }

    private fun abrirPrimeiro(
        enderecos: List<String>,
        porta: Int,
        impressao: String,
    ): Pair<Canal, String> {
        var ultimo: Exception? = null
        for (ip in enderecos.distinct()) {
            try {
                return Canal.abrir(ip, porta, impressao) to ip
            } catch (e: Exception) {
                ultimo = e
            }
        }
        throw ultimo ?: IllegalStateException("nenhum endereco")
    }

    private suspend fun parear(link: LinkDePareamento) {
        estadoAtual.value = Estado.Conectando
        val (canal, ip) = abrirPrimeiro(link.enderecos, link.porta, link.impressao)
        canal.use {
            val resposta = it.pedir(
                JSONObject().put("type", "pair").put("qr", link.codigo).put("name", Build.MODEL),
            )
            if (resposta.optString("type") != "pair") {
                estadoAtual.value = Estado.Falha(Motivo.QR_VENCIDO)
                return
            }
            cofre.salvar(
                PcSalvo(
                    enderecos = link.enderecos,
                    porta = link.porta,
                    impressao = link.impressao,
                    aparelho = resposta.getString("device"),
                    senha = resposta.getString("token"),
                ),
            )
            transmitir(it, ip)
        }
    }

    private suspend fun reconectar(pc: PcSalvo) {
        if (estadoAtual.value !is Estado.Falha) estadoAtual.value = Estado.Conectando
        val (canal, ip) = abrirPrimeiro(pc.enderecos + encontrados, pc.porta, pc.impressao)
        canal.use {
            val resposta = it.pedir(
                JSONObject().put("type", "auth").put("device", pc.aparelho).put("token", pc.senha),
            )
            if (resposta.optString("type") != "auth") {
                // O PC revogou este celular.
                if (resposta.optString("code") == "auth") cofre.esquecer()
                estadoAtual.value = Estado.Falha(Motivo.NAO_RECONHECIDO)
                return
            }
            transmitir(it, ip)
        }
    }

    /** Pede o video ao PC e envia enquanto a conexao durar. */
    private suspend fun transmitir(canal: Canal, ip: String) {
        val inicio = canal.pedir(JSONObject().put("type", "capabilities"))
        check(inicio.optString("type") == "start_stream") { "resposta inesperada" }
        val destino = DestinoDeVideo(
            ip = ip,
            porta = inicio.getInt("port"),
            chave = inicio.getString("key").chunked(2)
                .map { it.toInt(16).toByte() }
                .toByteArray(),
            // O numero vai de 0 a 2^32-1; `toInt` mantem os mesmos bits.
            sessao = inicio.getLong("session").toInt(),
        )
        destino.use {
            SaidaDeVideo.ligar(it)
            try {
                sinalDeVida(canal, ip)
            } finally {
                SaidaDeVideo.desligar(it)
            }
        }
    }

    /** PING a cada segundo, ate a conexao cair ou o usuario pedir outra coisa. */
    private suspend fun sinalDeVida(canal: Canal, ip: String) {
        while (linkPendente == null && !esquecerPedido) {
            val inicio = SystemClock.elapsedRealtime()
            val resposta = canal.pedir(JSONObject().put("type", "ping"))
            check(resposta.optString("type") == "pong") { "resposta inesperada" }
            estadoAtual.value = Estado.Conectado(ip, SystemClock.elapsedRealtime() - inicio)
            delay(1000)
        }
    }
}
