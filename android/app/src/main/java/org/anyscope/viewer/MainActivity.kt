package org.anyscope.viewer

import android.content.BroadcastReceiver
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbManager
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.MediaStore
import android.util.Log
import android.graphics.Matrix
import android.graphics.RectF
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.WindowManager
import android.widget.ImageView
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import org.anyscope.viewer.databinding.ActivityMainBinding
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class MainActivity : AppCompatActivity(), SessionCallback {
    private lateinit var binding: ActivityMainBinding
    private lateinit var usbManager: UsbManager
    private lateinit var usbPermissionIntent: android.app.PendingIntent
    private lateinit var session: UsbCameraSession

    private var latestJpeg: ByteArray? = null
    private val previewMatrix = Matrix()
    private lateinit var scaleGestureDetector: ScaleGestureDetector
    private var previewBaseScale = 1f
    private var previewBitmapWidth = 0
    private var previewBitmapHeight = 0
    private var lastTouchX = 0f
    private var lastTouchY = 0f
    private var isDragging = false

    private val usbReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (intent.action) {
                ACTION_USB_PERMISSION -> {
                    val device = intent.getParcelableExtraCompat<UsbDevice>(UsbManager.EXTRA_DEVICE)
                    val granted = intent.getBooleanExtra(UsbManager.EXTRA_PERMISSION_GRANTED, false)
                    if (device != null && granted) {
                        Log.i(TAG, "USB permission granted for ${device.vendorId}:${device.productId}")
                        startStreaming(device)
                    } else {
                        Log.w(TAG, "USB permission denied")
                        onError("USB permission was denied")
                    }
                }

                UsbManager.ACTION_USB_DEVICE_ATTACHED -> {
                    val device = intent.getParcelableExtraCompat<UsbDevice>(UsbManager.EXTRA_DEVICE)
                    if (device != null && isSupportedScope(device)) {
                        Log.i(TAG, "USB device attached")
                        requestPermissionOrStart(device)
                    }
                }

                UsbManager.ACTION_USB_DEVICE_DETACHED -> {
                    val device = intent.getParcelableExtraCompat<UsbDevice>(UsbManager.EXTRA_DEVICE)
                    if (device != null && isSupportedScope(device)) {
                        Log.i(TAG, "USB device detached")
                        session.stop()
                        latestJpeg = null
                        binding.captureButton.isEnabled = false
                        binding.previewImage.setImageDrawable(null)
                        resetPreviewTransform()
                        onStatus(
                            getString(R.string.status_waiting),
                            "The scope was detached. Reconnect it to resume the preview."
                        )
                    }
                }
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        binding = ActivityMainBinding.inflate(layoutInflater)
        setContentView(binding.root)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        Log.i(TAG, "MainActivity created")
        applySystemBarInsets()
        configurePreviewGestures()

        usbManager = getSystemService(UsbManager::class.java)
        val permissionFlags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            android.app.PendingIntent.FLAG_MUTABLE
        } else {
            0
        }
        usbPermissionIntent = android.app.PendingIntent.getBroadcast(
            this,
            0,
            Intent(ACTION_USB_PERMISSION).setPackage(packageName),
            permissionFlags
        )

        session = UsbCameraSession(applicationContext, usbManager, this)

        binding.reconnectButton.setOnClickListener {
            probeConnectedScope()
        }
        binding.captureButton.setOnClickListener {
            saveCurrentFrame()
        }

        registerUsbReceiver()
        handleLaunchIntent(intent)
        probeConnectedScope()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleLaunchIntent(intent)
    }

    override fun onDestroy() {
        Log.i(TAG, "MainActivity destroyed")
        unregisterReceiver(usbReceiver)
        session.shutdown()
        super.onDestroy()
    }

    override fun onStatus(title: String, detail: String) {
        binding.statusText.text = title
        binding.detailText.text = detail
    }

    override fun onFrame(frame: PreviewFrame) {
        latestJpeg = frame.jpeg
        binding.captureButton.isEnabled = true
        frame.bitmap?.let { bitmap ->
            val dimensionsChanged =
                bitmap.width != previewBitmapWidth || bitmap.height != previewBitmapHeight

            binding.previewImage.setImageBitmap(bitmap)
            previewBitmapWidth = bitmap.width
            previewBitmapHeight = bitmap.height

            if (dimensionsChanged || binding.previewImage.imageMatrix.isIdentity) {
                resetPreviewTransform()
            } else {
                binding.previewImage.imageMatrix = previewMatrix
            }
        }

        val detail = buildString {
            append("Frame ")
            append(frame.frameId)
            append("  Camera ")
            append(frame.cameraNum)
            append("  ")
            append(frame.jpeg.size / 1024)
            append(" KB")
            if (frame.fps > 0) {
                append("  ")
                append(frame.fps)
                append(" fps")
            }
            if (frame.buttonPressed) {
                append("  Button")
            }
        }
        onStatus("Streaming", detail)
    }

    override fun onError(message: String) {
        Log.e(TAG, message)
        onStatus("Scope unavailable", message)
        Toast.makeText(this, message, Toast.LENGTH_SHORT).show()
    }

    private fun handleLaunchIntent(intent: Intent?) {
        if (intent?.action != UsbManager.ACTION_USB_DEVICE_ATTACHED) {
            return
        }

        val device = intent.getParcelableExtraCompat<UsbDevice>(UsbManager.EXTRA_DEVICE)
        if (device != null && isSupportedScope(device)) {
            Log.i(TAG, "Launched from USB attach intent")
            requestPermissionOrStart(device)
        }
    }

    private fun probeConnectedScope() {
        val device = usbManager.deviceList.values.firstOrNull(::isSupportedScope)
        if (device == null) {
            Log.i(TAG, "No supported scope currently attached")
            onStatus(
                getString(R.string.status_waiting),
                getString(R.string.detail_waiting)
            )
            return
        }

        requestPermissionOrStart(device)
    }

    private fun requestPermissionOrStart(device: UsbDevice) {
        if (usbManager.hasPermission(device)) {
            Log.i(TAG, "Already have USB permission")
            startStreaming(device)
        } else {
            Log.i(TAG, "Requesting USB permission")
            onStatus("Requesting access", "Approve the Android USB prompt for this scope.")
            usbManager.requestPermission(device, usbPermissionIntent)
        }
    }

    private fun startStreaming(device: UsbDevice) {
        Log.i(TAG, "Starting USB session")
        session.start(device)
    }

    private fun saveCurrentFrame() {
        val jpeg = latestJpeg ?: run {
            Toast.makeText(this, "No frame available yet", Toast.LENGTH_SHORT).show()
            return
        }

        val displayName = "anyscope_${
            SimpleDateFormat("yyyyMMdd_HHmmss", Locale.US).format(Date())
        }.jpg"

        val values = ContentValues().apply {
            put(MediaStore.Images.Media.DISPLAY_NAME, displayName)
            put(MediaStore.Images.Media.MIME_TYPE, "image/jpeg")
            put(
                MediaStore.Images.Media.RELATIVE_PATH,
                Environment.DIRECTORY_PICTURES + "/AnyScope"
            )
        }

        val uri = contentResolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values)
        if (uri == null) {
            Toast.makeText(this, "Could not create capture entry", Toast.LENGTH_SHORT).show()
            return
        }

        contentResolver.openOutputStream(uri)?.use { output ->
            output.write(jpeg)
            output.flush()
        }

        Log.i(TAG, "Saved capture to MediaStore as $displayName")
        Toast.makeText(this, "Saved $displayName", Toast.LENGTH_SHORT).show()
    }

    private fun registerUsbReceiver() {
        val filter = IntentFilter().apply {
            addAction(ACTION_USB_PERMISSION)
            addAction(UsbManager.ACTION_USB_DEVICE_ATTACHED)
            addAction(UsbManager.ACTION_USB_DEVICE_DETACHED)
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            registerReceiver(usbReceiver, filter, RECEIVER_NOT_EXPORTED)
        } else {
            @Suppress("DEPRECATION")
            registerReceiver(usbReceiver, filter)
        }
    }

    private fun applySystemBarInsets() {
        val initialPadding = Insets.of(
            binding.root.paddingLeft,
            binding.root.paddingTop,
            binding.root.paddingRight,
            binding.root.paddingBottom
        )

        ViewCompat.setOnApplyWindowInsetsListener(binding.root) { view, insets ->
            val systemBars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
            view.setPadding(
                initialPadding.left + systemBars.left,
                initialPadding.top + systemBars.top,
                initialPadding.right + systemBars.right,
                initialPadding.bottom + systemBars.bottom
            )
            insets
        }

        ViewCompat.requestApplyInsets(binding.root)
    }

    private fun configurePreviewGestures() {
        binding.previewImage.scaleType = ImageView.ScaleType.MATRIX

        scaleGestureDetector = ScaleGestureDetector(
            this,
            object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
                override fun onScale(detector: ScaleGestureDetector): Boolean {
                    if (!hasPreviewContent()) {
                        return false
                    }

                    val currentScale = currentPreviewScale()
                    val minScale = previewBaseScale
                    val maxScale = previewBaseScale * MAX_ZOOM_FACTOR
                    val targetScale = (currentScale * detector.scaleFactor)
                        .coerceIn(minScale, maxScale)
                    val appliedScale = targetScale / currentScale

                    previewMatrix.postScale(
                        appliedScale,
                        appliedScale,
                        detector.focusX,
                        detector.focusY
                    )
                    constrainPreviewMatrix()
                    binding.previewImage.imageMatrix = previewMatrix
                    return true
                }
            }
        )

        binding.previewImage.setOnTouchListener { _, event ->
            if (!hasPreviewContent()) {
                return@setOnTouchListener false
            }

            scaleGestureDetector.onTouchEvent(event)

            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    lastTouchX = event.x
                    lastTouchY = event.y
                    isDragging = false
                }

                MotionEvent.ACTION_POINTER_DOWN -> {
                    isDragging = false
                }

                MotionEvent.ACTION_MOVE -> {
                    if (!scaleGestureDetector.isInProgress && event.pointerCount == 1) {
                        val dx = event.x - lastTouchX
                        val dy = event.y - lastTouchY
                        if (currentPreviewScale() > previewBaseScale + SCALE_EPSILON) {
                            previewMatrix.postTranslate(dx, dy)
                            constrainPreviewMatrix()
                            binding.previewImage.imageMatrix = previewMatrix
                            isDragging = true
                        }
                        lastTouchX = event.x
                        lastTouchY = event.y
                    }
                }

                MotionEvent.ACTION_UP,
                MotionEvent.ACTION_CANCEL -> {
                    isDragging = false
                }
            }

            true
        }

        binding.previewImage.addOnLayoutChangeListener { _, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom ->
            if ((right - left) != (oldRight - oldLeft) || (bottom - top) != (oldBottom - oldTop)) {
                resetPreviewTransform()
            }
        }
    }

    private fun resetPreviewTransform() {
        if (!hasPreviewContent()) {
            previewMatrix.reset()
            binding.previewImage.imageMatrix = previewMatrix
            return
        }

        val drawable = binding.previewImage.drawable ?: return
        val viewWidth = binding.previewImage.width.toFloat()
        val viewHeight = binding.previewImage.height.toFloat()
        if (viewWidth <= 0f || viewHeight <= 0f) {
            return
        }

        val drawableWidth = drawable.intrinsicWidth.toFloat()
        val drawableHeight = drawable.intrinsicHeight.toFloat()
        if (drawableWidth <= 0f || drawableHeight <= 0f) {
            return
        }

        previewMatrix.reset()

        val scale = minOf(viewWidth / drawableWidth, viewHeight / drawableHeight)
        previewBaseScale = scale
        previewMatrix.setScale(scale, scale)

        val content = RectF(0f, 0f, drawableWidth, drawableHeight)
        previewMatrix.mapRect(content)
        val dx = (viewWidth - content.width()) / 2f - content.left
        val dy = (viewHeight - content.height()) / 2f - content.top
        previewMatrix.postTranslate(dx, dy)

        binding.previewImage.imageMatrix = previewMatrix
    }

    private fun constrainPreviewMatrix() {
        val drawable = binding.previewImage.drawable ?: return
        val viewWidth = binding.previewImage.width.toFloat()
        val viewHeight = binding.previewImage.height.toFloat()
        if (viewWidth <= 0f || viewHeight <= 0f) {
            return
        }

        val content = RectF(
            0f,
            0f,
            drawable.intrinsicWidth.toFloat(),
            drawable.intrinsicHeight.toFloat()
        )
        previewMatrix.mapRect(content)

        val dx = when {
            content.width() <= viewWidth -> (viewWidth - content.width()) / 2f - content.left
            content.left > 0f -> -content.left
            content.right < viewWidth -> viewWidth - content.right
            else -> 0f
        }

        val dy = when {
            content.height() <= viewHeight -> (viewHeight - content.height()) / 2f - content.top
            content.top > 0f -> -content.top
            content.bottom < viewHeight -> viewHeight - content.bottom
            else -> 0f
        }

        previewMatrix.postTranslate(dx, dy)
    }

    private fun currentPreviewScale(): Float {
        val values = FloatArray(9)
        previewMatrix.getValues(values)
        return values[Matrix.MSCALE_X]
    }

    private fun hasPreviewContent(): Boolean {
        return binding.previewImage.drawable != null
    }

    private fun isSupportedScope(device: UsbDevice): Boolean {
        return SUPPORTED_IDS.any { (vendorId, productId) ->
            device.vendorId == vendorId && device.productId == productId
        }
    }

    @Suppress("DEPRECATION")
    private inline fun <reified T> Intent.getParcelableExtraCompat(name: String): T? {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            getParcelableExtra(name, T::class.java)
        } else {
            getParcelableExtra(name)
        }
    }

    companion object {
        private const val TAG = "AnyScopeViewer"
        private const val MAX_ZOOM_FACTOR = 5f
        private const val SCALE_EPSILON = 0.01f
        private const val ACTION_USB_PERMISSION = "org.anyscope.viewer.USB_PERMISSION"
        private val SUPPORTED_IDS = listOf(
            0x2CE3 to 0x3828,
            0x0329 to 0x2022
        )
    }
}
