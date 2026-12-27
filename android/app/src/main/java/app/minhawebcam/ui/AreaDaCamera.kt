package app.minhawebcam.ui

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.net.Uri
import android.provider.Settings
import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import app.minhawebcam.R
import app.minhawebcam.camera.CameraDeVisualizacao

/** Quadro da camera, em 3:4 com o celular em pe e 4:3 deitado. */
@Composable
fun AreaDaCamera(modifier: Modifier = Modifier) {
    val deitado =
        LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE
    Box(modifier, contentAlignment = Alignment.Center) {
        Box(
            modifier = Modifier
                .aspectRatio(if (deitado) 4f / 3f else 3f / 4f)
                .background(Color.Black),
            contentAlignment = Alignment.Center,
        ) {
            // A previa do Android Studio nao tem camera.
            if (!LocalInspectionMode.current) ConteudoDaCamera()
        }
    }
}

@Composable
private fun ConteudoDaCamera() {
    val contexto = LocalContext.current
    fun temPermissao() =
        contexto.checkSelfPermission(Manifest.permission.CAMERA) ==
            PackageManager.PERMISSION_GRANTED

    var permitido by remember { mutableStateOf(temPermissao()) }
    var jaPediu by rememberSaveable { mutableStateOf(false) }
    val pedido = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { permitido = it }

    LaunchedEffect(Unit) {
        if (!permitido && !jaPediu) {
            jaPediu = true
            pedido.launch(Manifest.permission.CAMERA)
        }
    }
    // Confere de novo quando o usuario volta das configuracoes.
    val focado = LocalWindowInfo.current.isWindowFocused
    LaunchedEffect(focado) { permitido = temPermissao() }

    if (permitido) {
        ImagemDaCamera()
    } else {
        Column(
            modifier = Modifier.padding(16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = stringResource(R.string.sem_permissao_camera),
                color = Color.White,
                textAlign = TextAlign.Center,
            )
            Button(onClick = { pedido.launch(Manifest.permission.CAMERA) }) {
                Text(stringResource(R.string.permitir_camera))
            }
            // Se o Android parou de perguntar, so as configuracoes resolvem.
            Button(
                onClick = {
                    contexto.startActivity(
                        Intent(
                            Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                            Uri.fromParts("package", contexto.packageName, null),
                        ),
                    )
                },
            ) {
                Text(stringResource(R.string.abrir_configuracoes))
            }
        }
    }
}

@Composable
private fun ImagemDaCamera() {
    val contexto = LocalContext.current
    var falha by remember { mutableStateOf(false) }
    var medida by remember { mutableStateOf<Pair<Int, Int>?>(null) }
    var frontal by rememberSaveable { mutableStateOf(true) }
    val camera = remember {
        CameraDeVisualizacao(
            contexto,
            aoFalhar = { falha = it },
            aoMedir = { fps, kbps -> medida = fps to kbps },
        )
    }
    DisposableEffect(camera) { onDispose { camera.encerrar() } }
    // Na primeira vez e igual ao padrao da camera, entao nao faz nada.
    LaunchedEffect(frontal) { camera.trocarCamera(frontal) }

    AndroidView(
        factory = { c ->
            SurfaceView(c).apply {
                keepScreenOn = true
                val tamanho = camera.tamanhoIdeal()
                holder.addCallback(
                    object : SurfaceHolder.Callback {
                        override fun surfaceCreated(holder: SurfaceHolder) = Unit

                        override fun surfaceChanged(
                            holder: SurfaceHolder,
                            format: Int,
                            width: Int,
                            height: Int,
                        ) {
                            // So abre quando a superficie tiver o tamanho pedido.
                            if (width == tamanho.width && height == tamanho.height) {
                                camera.abrir(holder.surface)
                            }
                        }

                        // Ao sair do app, a camera e liberada aqui.
                        override fun surfaceDestroyed(holder: SurfaceHolder) = camera.fechar()
                    },
                )
                holder.setFixedSize(tamanho.width, tamanho.height)
            }
        },
    )
    val temAsDuas = remember { camera.temFrontal() && camera.temTraseira() }
    if (temAsDuas) {
        Button(
            onClick = { frontal = !frontal },
            modifier = Modifier
                .fillMaxSize()
                .wrapContentSize(Alignment.TopEnd)
                .padding(8.dp),
        ) {
            Text(
                stringResource(
                    if (frontal) {
                        R.string.usar_camera_traseira
                    } else {
                        R.string.usar_camera_frontal
                    },
                ),
            )
        }
    }
    medida?.let { (fps, kbps) ->
        Text(
            text = stringResource(R.string.codificando, fps, kbps),
            color = Color.White,
            modifier = Modifier
                .fillMaxSize()
                .wrapContentSize(Alignment.BottomCenter)
                .padding(8.dp)
                .background(Color.Black.copy(alpha = 0.6f))
                .padding(horizontal = 8.dp, vertical = 4.dp),
        )
    }
    if (falha) {
        Text(
            text = stringResource(R.string.camera_indisponivel),
            color = Color.White,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(16.dp),
        )
    }
}
