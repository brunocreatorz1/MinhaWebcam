package app.minhawebcam.rede

import android.os.SystemClock
import android.util.Log
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.NetworkInterface
import java.net.SocketTimeoutException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import org.json.JSONException
import org.json.JSONObject

// Os mesmos valores de protocol/README.md, secao 2.
private const val PORTA_DESCOBERTA = 47810
private const val PERGUNTA = "MINHAWEBCAM_DISCOVER 1"
private const val TAMANHO_MAXIMO = 512
private const val MAXIMO_DE_COMPUTADORES = 10

/** Um PC que respondeu. Ainda nao e confiavel: isso vem com o pareamento. */
data class Computador(val nome: String, val ip: String, val porta: Int)

/** Pergunta "quem e MinhaWebcam?" para a rede local e junta as respostas. */
suspend fun procurarComputadores(prazoMs: Long = 1500): List<Computador> =
    withContext(Dispatchers.IO) {
        val achados = LinkedHashSet<Computador>()
        try {
            DatagramSocket().use { socket ->
                socket.broadcast = true
                socket.soTimeout = 200
                val pergunta = PERGUNTA.toByteArray()
                for (destino in enderecosDeBroadcast()) {
                    try {
                        socket.send(
                            DatagramPacket(pergunta, pergunta.size, destino, PORTA_DESCOBERTA),
                        )
                    } catch (e: IOException) {
                        // Uma placa sem rede nao impede de tentar as outras.
                        Log.d("MinhaWebcam", "Nao foi possivel perguntar a $destino", e)
                    }
                }

                // Um byte a mais que o limite revela resposta grande demais.
                val buffer = ByteArray(TAMANHO_MAXIMO + 1)
                val fim = SystemClock.elapsedRealtime() + prazoMs
                while (SystemClock.elapsedRealtime() < fim &&
                    achados.size < MAXIMO_DE_COMPUTADORES
                ) {
                    ensureActive()
                    val pacote = DatagramPacket(buffer, buffer.size)
                    try {
                        socket.receive(pacote)
                    } catch (e: SocketTimeoutException) {
                        continue
                    }
                    lerResposta(pacote)?.let { achados.add(it) }
                }
            }
        } catch (e: IOException) {
            Log.d("MinhaWebcam", "Sem rede para procurar", e)
        } catch (e: SecurityException) {
            Log.w("MinhaWebcam", "Sem permissao de rede local", e)
        }
        achados.toList()
    }

/** Endereco "para todos" de cada rede ligada, mais o geral. */
private fun enderecosDeBroadcast(): Set<InetAddress> {
    val enderecos = LinkedHashSet<InetAddress>()
    NetworkInterface.getNetworkInterfaces()?.toList().orEmpty()
        .filter { it.isUp && !it.isLoopback }
        .flatMap { it.interfaceAddresses }
        .mapNotNull { it.broadcast }
        .forEach { enderecos.add(it) }
    enderecos.add(InetAddress.getByName("255.255.255.255"))
    return enderecos
}

/** Aceita somente o formato esperado, vindo da rede local. */
private fun lerResposta(pacote: DatagramPacket): Computador? {
    val origem = pacote.address ?: return null
    if (!origem.isSiteLocalAddress && !origem.isLinkLocalAddress) return null
    if (pacote.length > TAMANHO_MAXIMO) return null
    val ip = origem.hostAddress ?: return null
    return try {
        val json = JSONObject(String(pacote.data, 0, pacote.length, Charsets.UTF_8))
        val nome = json.getString("name")
            .filter { it.isLetterOrDigit() || it == '-' || it == '_' }
            .take(63)
        val porta = json.getInt("port")
        if (json.getInt("v") != 1 || nome.isEmpty() || porta !in 1..65535) {
            null
        } else {
            Computador(nome, ip, porta)
        }
    } catch (e: JSONException) {
        null
    }
}
