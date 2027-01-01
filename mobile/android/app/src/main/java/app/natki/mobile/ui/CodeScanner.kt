package app.natki.mobile.ui

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.view.LifecycleCameraController
import androidx.camera.view.PreviewView
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.natki.mobile.core.attempt
import app.natki.mobile.diag.LogCategory
import app.natki.mobile.diag.NatkiLog
import app.natki.mobile.ui.theme.NatkiTheme
import com.google.zxing.BinaryBitmap
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.util.concurrent.Executors

internal fun hasCamera(context: Context): Boolean = context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)

private fun mayUseCamera(context: Context) =
    ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED

/** The camera, and whatever QR code it sees goes to [found], over and over. Nothing is looked for while [isBusy]. */
@Composable
internal fun CodeScanner(isBusy: Boolean, found: (String) -> Unit, modifier: Modifier = Modifier) {
    val colors = NatkiTheme.colors
    val words = NatkiTheme.strings.devices
    val context = LocalContext.current
    var isAllowed by remember { mutableStateOf(mayUseCamera(context)) }
    // Android doesn't ask a third time, only its settings help then
    var isRefused by remember { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { yes ->
        isAllowed = yes
        isRefused = !yes && context is Activity && !ActivityCompat.shouldShowRequestPermissionRationale(context, Manifest.permission.CAMERA)
    }
    // Allowed in the settings meanwhile
    LifecycleStartEffect(Unit) {
        isAllowed = mayUseCamera(context)
        onStopOrDispose {}
    }
    Box(modifier.fillMaxWidth().height(260.dp).clip(RoundedCornerShape(22.dp)).background(Color.Black), contentAlignment = Alignment.Center) {
        if (isAllowed) {
            Camera(found, Modifier.fillMaxSize().semantics { contentDescription = words.scan })
            Canvas(Modifier.size(176.dp)) { drawCorners(if (isBusy) colors.accent else Color.White) }
        } else {
            Canvas(Modifier.fillMaxSize().padding(42.dp)) { drawCorners(colors.textTertiary) }
            if (isRefused) {
                NatkiPill(
                    { context.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))) },
                    label = words.cameraSettings,
                )
            } else {
                NatkiPill({ ask.launch(Manifest.permission.CAMERA) }, label = words.cameraOn, tone = PillTone.MAIN)
            }
        }
    }
}

@Composable
private fun Camera(found: (String) -> Unit, modifier: Modifier) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val tell by rememberUpdatedState(found)
    val controller = remember { LifecycleCameraController(context) }
    DisposableEffect(owner) {
        val reading = Executors.newSingleThreadExecutor()
        controller.setEnabledUseCases(LifecycleCameraController.IMAGE_ANALYSIS)
        controller.setImageAnalysisAnalyzer(reading, QrReader { text -> ContextCompat.getMainExecutor(context).execute { tell(text) } })
        attempt {
            if (!controller.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA)) controller.cameraSelector = CameraSelector.DEFAULT_FRONT_CAMERA
        }
        // The camera can be held by another app, or switched off for the whole phone
        attempt { controller.bindToLifecycle(owner) }.onFailure { NatkiLog.warn(LogCategory.APP, "The camera didn't open", it.javaClass.simpleName) }
        onDispose {
            controller.unbind()
            controller.clearImageAnalysisAnalyzer()
            reading.shutdown()
        }
    }
    AndroidView(
        factory = {
            PreviewView(it).apply {
                // The other way has a window of its own, which ignores round corners and lags behind a moving sheet
                implementationMode = PreviewView.ImplementationMode.COMPATIBLE
                this.controller = controller
            }
        },
        modifier = modifier,
    )
}

/** Reads the brightness alone, all there is to a QR code. */
private class QrReader(private val found: (String) -> Unit) : ImageAnalysis.Analyzer {
    private val reader = QRCodeReader()
    private var light = ByteArray(0)

    override fun analyze(image: ImageProxy) = image.use {
        val plane = image.planes[0]
        val size = plane.buffer.remaining()
        if (light.size != size) light = ByteArray(size)
        plane.buffer.get(light)
        readQr(reader, light, plane.rowStride, image.width, image.height)?.let(found)
        Unit
    }
}

internal fun readQr(reader: QRCodeReader, light: ByteArray, stride: Int, width: Int, height: Int): String? = try {
    reader.decode(BinaryBitmap(HybridBinarizer(PlanarYUVLuminanceSource(light, stride, height, 0, 0, width, height, false)))).text
} catch (_: ReaderException) {
    // Most pictures have none
    null
} finally {
    reader.reset()
}

private fun DrawScope.drawCorners(ink: Color) {
    val arm = 48.dp.toPx()
    val round = 18.dp.toPx()
    // One line each, where two see-through ones overlap there is a bright spot
    val corners = Path()
    for (right in listOf(false, true)) for (bottom in listOf(false, true)) {
        val x = if (right) size.width else 0f
        val y = if (bottom) size.height else 0f
        val inX = if (right) -1 else 1
        val inY = if (bottom) -1 else 1
        corners.moveTo(x + inX * arm, y)
        corners.lineTo(x + inX * round, y)
        corners.quadraticTo(x, y, x, y + inY * round)
        corners.lineTo(x, y + inY * arm)
    }
    drawPath(corners, ink, style = Stroke(3.dp.toPx(), cap = StrokeCap.Round))
}
