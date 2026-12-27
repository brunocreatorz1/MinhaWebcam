package app.minhawebcam.rede

import android.content.Context
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.media.MediaCodec
import android.os.Build
import android.os.SystemClock
import android.util.Log
import android.util.Size
import app.minhawebcam.video.ConfiguracaoDeVideo
import app.minhawebcam.video.DestinoDeVideo
import app.minhawebcam.video.SaidaDeVideo
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.withContext
import org.json.JSONArray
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
class Conector(private val cofre: Cofre, private val contexto: Context) {
    private val estadoAtual = MutableStateFlow<Estado>(Estado.SemPc)
    val estado: StateFlow<Estado> = estadoAtual

    private val preferencias =
        contexto.getSharedPreferences("minhawebcam", Context.MODE_PRIVATE)

    /** Qualidade escolhida no app: "auto", "480", "720" ou "1080". */
    private val qualidadeAtual = MutableStateFlow(
        preferencias.getString("qualidade", "auto") ?: "auto",
    )
    val qualidade: StateFlow<String> = qualidadeAtual

    @Volatile
    private var transmitindo = false

    @Volatile
    private var renegociarPedido = false

    /**
     * Troca a qualidade e guarda a escolha. Se estiver transmitindo,
     * reconecta para renegociar com o PC (leva um ou dois segundos).
     */
    fun definirQualidade(nova: String) {
        if (nova == qualidadeAtual.value) return
        qualidadeAtual.value = nova
        preferencias.edit().putString("qualidade", nova).apply()
        if (transmitindo) renegociarPedido = true
    }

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

    /**
     * O que este celular sabe fazer: cameras, tamanhos 16:9 que cada uma
     * aceita para o codificador, fps maximo e codecs. O PC escolhe a
     * qualidade a partir daqui e responde no `start_stream`.
     */
    private fun capacidades(): JSONObject {
        val gerente = contexto.getSystemService(CameraManager::class.java)
            ?: return JSONObject().put("type", "capabilities")
        val escada = listOf(
            Size(1920, 1080), Size(1280, 720), Size(960, 540),
            Size(854, 480), Size(640, 360),
        )
        val cameras = JSONArray()
        var maxFps = 30
        for (id in gerente.cameraIdList) {
            runCatching {
                val caracteristicas = gerente.getCameraCharacteristics(id)
                val lado = when (caracteristicas.get(CameraCharacteristics.LENS_FACING)) {
                    CameraCharacteristics.LENS_FACING_FRONT -> "front"
                    CameraCharacteristics.LENS_FACING_BACK -> "back"
                    else -> return@runCatching
                }
                val oferecidos = caracteristicas
                    .get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
                    ?.getOutputSizes(MediaCodec::class.java)
                    ?.toSet()
                    .orEmpty()
                val tamanhos = JSONArray()
                for (tamanho in escada) {
                    if (tamanho in oferecidos) {
                        tamanhos.put(JSONArray().put(tamanho.width).put(tamanho.height))
                    }
                }
                if (tamanhos.length() == 0) return@runCatching
                cameras.put(JSONObject().put("facing", lado).put("sizes", tamanhos))
                // O fps combinado tem que funcionar nas duas cameras.
                val fps = caracteristicas
                    .get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES)
                    ?.maxOfOrNull { it.upper }
                    ?: 30
                maxFps = minOf(maxFps, fps)
            }
        }
        val mensagem = JSONObject()
            .put("type", "capabilities")
            .put("codecs", JSONArray().put("h264"))
            .put("cameras", cameras)
            .put("max_fps", maxFps)
        // A escolha do usuario vai junto; "auto" deixa o PC decidir.
        val preferido = when (qualidadeAtual.value) {
            "480" -> JSONArray().put(854).put(480)
            "720" -> JSONArray().put(1280).put(720)
            "1080" -> JSONArray().put(1920).put(1080)
            else -> null
        }
        if (preferido != null) mensagem.put("prefer", preferido)
        return mensagem
    }

    /** Pede o video ao PC e envia enquanto a conexao durar. */
    private suspend fun transmitir(canal: Canal, ip: String) {
        val inicio = canal.pedir(capacidades())
        check(inicio.optString("type") == "start_stream") { "resposta inesperada" }
        // Confere a qualidade que o PC escolheu antes de aplicar.
        check(inicio.optString("codec", "h264") == "h264") { "codec nao suportado" }
        val largura = inicio.optInt("width", 1280)
        val altura = inicio.optInt("height", 720)
        check(largura in 320..1920 && altura in 240..1080) { "tamanho invalido" }
        check(largura % 2 == 0 && altura % 2 == 0) { "tamanho impar" }
        SaidaDeVideo.aplicarConfiguracao(
            ConfiguracaoDeVideo(
                largura = largura,
                altura = altura,
                fps = inicio.optInt("fps", 30).coerceIn(10, 30),
                bitrate = inicio.optInt("bitrate", 6_000_000)
                    .coerceIn(500_000, 20_000_000),
            ),
        )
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
            transmitindo = true
            try {
                sinalDeVida(canal, ip)
            } finally {
                transmitindo = false
                renegociarPedido = false
                SaidaDeVideo.desligar(it)
            }
        }
    }

    /**
     * PING a cada meio segundo, ate a conexao cair ou o usuario pedir
     * outra coisa. Se o PC perdeu pacotes, a resposta ao ping e um
     * `request_keyframe`: pede o quadro completo e pinga de novo.
     */
    private suspend fun sinalDeVida(canal: Canal, ip: String) {
        while (linkPendente == null && !esquecerPedido && !renegociarPedido) {
            val inicio = SystemClock.elapsedRealtime()
            val resposta = canal.pedir(JSONObject().put("type", "ping"))
            when (resposta.optString("type")) {
                "pong" -> estadoAtual.value =
                    Estado.Conectado(ip, SystemClock.elapsedRealtime() - inicio)
                "request_keyframe" -> SaidaDeVideo.pedirKeyframe()
                else -> error("resposta inesperada")
            }
            delay(500)
        }
    }
}
