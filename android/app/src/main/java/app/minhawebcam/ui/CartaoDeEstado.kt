package app.minhawebcam.ui

import android.Manifest
import android.content.Context
import android.util.Log
import android.widget.Toast
import androidx.compose.material3.OutlinedButton
import androidx.compose.runtime.collectAsState
import app.minhawebcam.rede.Cofre
import app.minhawebcam.rede.Conector
import app.minhawebcam.rede.Estado
import app.minhawebcam.rede.Motivo
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import android.content.pm.PackageManager
import android.os.Build
import android.os.SystemClock
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.activity.ComponentActivity
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.repeatOnLifecycle
import app.minhawebcam.R
import app.minhawebcam.rede.Computador
import app.minhawebcam.rede.procurarComputadores
import kotlinx.coroutines.delay

private const val INTERVALO_DE_BUSCA = 2000L
private const val ESQUECER_DEPOIS_DE = 10_000L

/** A partir do Android 17 o app precisa pedir para usar a rede local. */
private const val ANDROID_17 = 37

/** Cartao de baixo: acha o PC, pareia pelo QR Code e mostra a conexao. */
@Composable
fun CartaoDeEstado() {
    val contexto = LocalContext.current
    fun temPermissao() = Build.VERSION.SDK_INT < ANDROID_17 ||
        contexto.checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) ==
        PackageManager.PERMISSION_GRANTED

    var permitido by remember { mutableStateOf(temPermissao()) }
    val pedido = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { permitido = it }
    val computadores = if (permitido) buscaContinua() else emptyList()

    val conector = remember {
        Conector(Cofre(contexto.applicationContext), contexto.applicationContext)
    }
    val estado by conector.estado.collectAsState()
    val qualidade by conector.qualidade.collectAsState()
    conector.encontrados = computadores.map { it.ip }
    val ciclo = (LocalActivity.current as? ComponentActivity)?.lifecycle
    if (permitido && ciclo != null) {
        LaunchedEffect(ciclo, conector) {
            // So conecta com o app visivel.
            ciclo.repeatOnLifecycle(Lifecycle.State.STARTED) { conector.manter() }
        }
    }

    Card(Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val atual = estado
            Titulo(atual)
            Text(
                text = stringResource(R.string.qualidade),
                style = MaterialTheme.typography.titleSmall,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((valor, rotulo) in listOf(
                    "auto" to "Auto",
                    "480" to "480p",
                    "720" to "720p",
                    "1080" to "1080p",
                )) {
                    if (qualidade == valor) {
                        Button(
                            onClick = { conector.definirQualidade(valor) },
                            modifier = Modifier.weight(1f),
                        ) {
                            Text(rotulo)
                        }
                    } else {
                        OutlinedButton(
                            onClick = { conector.definirQualidade(valor) },
                            modifier = Modifier.weight(1f),
                        ) {
                            Text(rotulo)
                        }
                    }
                }
            }

            if (!permitido) {
                Text(stringResource(R.string.sem_permissao_rede))
                Button(
                    onClick = { pedido.launch(Manifest.permission.ACCESS_LOCAL_NETWORK) },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(stringResource(R.string.permitir_rede))
                }
            } else if (atual is Estado.Conectado) {
                Text(stringResource(R.string.detalhe_conectado, atual.ip, atual.atrasoMs))
                OutlinedButton(
                    onClick = { conector.esquecer() },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(stringResource(R.string.esquecer_pc))
                }
            } else {
                if (atual is Estado.Falha) {
                    Text(stringResource(mensagem(atual.motivo)))
                }
                if (computadores.isEmpty()) {
                    Text(
                        text = stringResource(R.string.checklist),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                } else {
                    for (computador in computadores) {
                        Text(
                            text = "${computador.nome}  •  ${computador.ip}",
                            style = MaterialTheme.typography.titleSmall,
                            color = MaterialTheme.colorScheme.primary,
                        )
                    }
                }
                Button(
                    onClick = { lerQrCode(contexto, conector::lerQr) },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(stringResource(R.string.escanear_qr))
                }
            }
        }
    }
}

@Composable
private fun Titulo(estado: Estado) {
    val (cor, texto) = when (estado) {
        is Estado.Conectado -> Color(0xFF4CAF50) to R.string.conectado
        Estado.Conectando -> Color(0xFF8AB4F8) to R.string.conectando
        else -> Color(0xFFFFC107) to R.string.aguardando
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(
            Modifier
                .size(10.dp)
                .background(cor, CircleShape),
        )
        Spacer(Modifier.width(8.dp))
        Text(text = stringResource(texto), style = MaterialTheme.typography.titleMedium)
    }
}

private fun mensagem(motivo: Motivo) = when (motivo) {
    Motivo.QR_INVALIDO -> R.string.qr_invalido
    Motivo.QR_VENCIDO -> R.string.qr_vencido
    Motivo.SEM_RESPOSTA -> R.string.sem_resposta
    Motivo.NAO_RECONHECIDO -> R.string.nao_reconhecido
}

/** Abre o leitor do Google, que nao exige permissao de camera. */
private fun lerQrCode(contexto: Context, aoLer: (String) -> Unit) {
    val opcoes = GmsBarcodeScannerOptions.Builder()
        .setBarcodeFormats(Barcode.FORMAT_QR_CODE)
        .enableAutoZoom()
        .build()
    GmsBarcodeScanning.getClient(contexto, opcoes)
        .startScan()
        .addOnSuccessListener { codigo -> codigo.rawValue?.let(aoLer) }
        .addOnFailureListener { erro ->
            Log.w("MinhaWebcam", "Leitor de QR Code falhou", erro)
            Toast.makeText(contexto, R.string.leitor_falhou, Toast.LENGTH_LONG).show()
        }
}

/** Procura de tempos em tempos, somente com o app visivel. */
@Composable
private fun buscaContinua(): List<Computador> {
    var lista by remember { mutableStateOf(emptyList<Computador>()) }
    val ciclo = (LocalActivity.current as? ComponentActivity)?.lifecycle
    if (LocalInspectionMode.current || ciclo == null) return lista

    LaunchedEffect(ciclo) {
        ciclo.repeatOnLifecycle(Lifecycle.State.STARTED) {
            val vistos = LinkedHashMap<Computador, Long>()
            while (true) {
                val achados = procurarComputadores()
                val agora = SystemClock.elapsedRealtime()
                achados.forEach { vistos[it] = agora }
                // Uma resposta perdida nao faz o PC sumir na hora.
                vistos.values.removeAll { agora - it > ESQUECER_DEPOIS_DE }
                lista = vistos.keys.toList()
                delay(INTERVALO_DE_BUSCA)
            }
        }
    }
    return lista
}
