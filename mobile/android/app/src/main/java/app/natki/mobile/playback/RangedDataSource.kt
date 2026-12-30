package app.natki.mobile.playback

import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.HttpUtil
import androidx.media3.datasource.TransferListener

/**
 * Reads progressive googlevideo links in bounded ranges. YouTube throttles a request for a whole
 * file to roughly playback speed (~30 KB/s) but serves short ranges at full speed.
 */
@OptIn(UnstableApi::class)
class RangedDataSource(private val upstream: DataSource) : DataSource {
    class Factory(private val upstream: DataSource.Factory) : DataSource.Factory {
        override fun createDataSource(): DataSource = RangedDataSource(upstream.createDataSource())
    }

    private var spec: DataSpec? = null
    private var position = 0L
    private var remaining = 0L

    override fun addTransferListener(transferListener: TransferListener) =
        upstream.addTransferListener(transferListener)

    override fun open(dataSpec: DataSpec): Long {
        spec = null
        val wantsMore = dataSpec.length == C.LENGTH_UNSET.toLong() || dataSpec.length > CHUNK_BYTES
        if (!wantsMore || !isProgressiveGoogleVideo(dataSpec.uri)) return upstream.open(dataSpec)

        val opened = upstream.open(dataSpec.withRange(dataSpec.position, CHUNK_BYTES))
        val total = upstream.responseHeaders.entries
            .firstOrNull { it.key.equals("Content-Range", ignoreCase = true) }
            ?.let { HttpUtil.getDocumentSize(it.value.firstOrNull()) }
            ?.takeIf { it != C.LENGTH_UNSET.toLong() }
            ?: return opened

        val available = total - dataSpec.position
        val length = if (dataSpec.length == C.LENGTH_UNSET.toLong()) available else minOf(dataSpec.length, available)
        spec = dataSpec
        position = dataSpec.position
        remaining = length
        return length
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        val source = spec ?: return upstream.read(buffer, offset, length)
        if (length == 0) return 0
        if (remaining == 0L) return C.RESULT_END_OF_INPUT
        val wanted = minOf(length.toLong(), remaining).toInt()
        var count = upstream.read(buffer, offset, wanted)
        if (count == C.RESULT_END_OF_INPUT) {
            upstream.close()
            upstream.open(source.withRange(position, minOf(CHUNK_BYTES, remaining)))
            count = upstream.read(buffer, offset, wanted)
            if (count == C.RESULT_END_OF_INPUT) return count
        }
        position += count
        remaining -= count
        return count
    }

    override fun getUri(): Uri? = upstream.uri

    override fun getResponseHeaders(): Map<String, List<String>> = upstream.responseHeaders

    override fun close() {
        spec = null
        upstream.close()
    }

    private fun DataSpec.withRange(position: Long, length: Long): DataSpec =
        buildUpon().setPosition(position).setLength(length).build()

    /** HLS segments share the host but use path-style URLs and are already short. */
    private fun isProgressiveGoogleVideo(uri: Uri): Boolean =
        uri.host?.endsWith(".googlevideo.com") == true && uri.path == "/videoplayback"

    private companion object {
        const val CHUNK_BYTES = 1024L * 1024L
    }
}
