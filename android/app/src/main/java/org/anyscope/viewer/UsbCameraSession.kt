package org.anyscope.viewer

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.hardware.usb.UsbConstants
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbDeviceConnection
import android.hardware.usb.UsbEndpoint
import android.hardware.usb.UsbInterface
import android.hardware.usb.UsbManager
import android.os.Handler
import android.os.Looper
import android.util.Log
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicBoolean

private const val INTERFACE_IAP = 0
private const val INTERFACE_VIDEO = 1
private const val ALT_SETTING_VIDEO = 1
private const val ALT_SETTING_IDLE = 0
private const val EP_VIDEO_OUT = 0x01
private const val EP_VIDEO_IN = 0x81
private const val EP_IAP_OUT = 0x02
private const val EP_IAP_IN = 0x82
private const val USB_TIMEOUT_MS = 1_000
private const val HEARTBEAT_TIMEOUT_MS = 100
private const val HEARTBEAT_DRAIN_LIMIT = 30
private const val READ_BUFFER_SIZE = 64 * 1024
private const val USB_RECIPIENT_ENDPOINT = 0x02
private val MAGIC_INIT = byteArrayOf(0xFF.toByte(), 0x55, 0xFF.toByte(), 0x55, 0xEE.toByte(), 0x10)
private val CONNECT_CMD = byteArrayOf(0xBB.toByte(), 0xAA.toByte(), 0x05, 0x00, 0x00)

data class PreviewFrame(
    val frameId: Int,
    val cameraNum: Int,
    val buttonPressed: Boolean,
    val jpeg: ByteArray,
    val bitmap: Bitmap?,
    val fps: Int
)

interface SessionCallback {
    fun onStatus(title: String, detail: String)
    fun onFrame(frame: PreviewFrame)
    fun onError(message: String)
}

class UsbCameraSession(
    private val context: Context,
    private val usbManager: UsbManager,
    private val callback: SessionCallback
) {
    private val executor: ExecutorService = Executors.newSingleThreadExecutor()
    private val mainHandler = Handler(Looper.getMainLooper())
    private val stopRequested = AtomicBoolean(false)
    private val sessionToken = AtomicInteger(0)

    @Volatile
    private var connection: UsbDeviceConnection? = null

    fun start(device: UsbDevice) {
        val token = sessionToken.incrementAndGet()
        stopRequested.set(true)
        connection?.close()
        executor.execute {
            if (token != sessionToken.get()) {
                return@execute
            }

            stopRequested.set(false)
            runCatching { stream(device, token) }
                .onFailure { error ->
                    if (token == sessionToken.get() && !stopRequested.get()) {
                        postError(error.message ?: "Streaming failed")
                    }
                }
        }
    }

    fun stop() {
        sessionToken.incrementAndGet()
        stopRequested.set(true)
        connection?.close()
        connection = null
    }

    fun shutdown() {
        stop()
        executor.shutdownNow()
    }

    private fun stream(device: UsbDevice, token: Int) {
        Log.i(TAG, "Opening scope ${describeDevice(device)}")
        postStatus("Opening scope", describeDevice(device))

        val deviceConnection = usbManager.openDevice(device)
            ?: throw IllegalStateException("Android refused to open the USB device")
        connection = deviceConnection

        logInterfaces(device)

        val iapInterface = findInterface(device, INTERFACE_IAP, ALT_SETTING_IDLE)
            ?: throw IllegalStateException("Missing control interface")
        val videoActiveInterface = findInterface(device, INTERFACE_VIDEO, ALT_SETTING_VIDEO)
            ?: throw IllegalStateException("Missing active video interface")
        val videoIdleInterface = findInterface(device, INTERFACE_VIDEO, ALT_SETTING_IDLE)

        val iapIn = findEndpoint(iapInterface, EP_IAP_IN)
            ?: throw IllegalStateException("Missing iAP input endpoint")
        val iapOut = findEndpoint(iapInterface, EP_IAP_OUT)
            ?: throw IllegalStateException("Missing iAP output endpoint")
        val videoIn = findEndpoint(videoActiveInterface, EP_VIDEO_IN)
            ?: throw IllegalStateException("Missing video input endpoint")
        val videoOut = findEndpoint(videoActiveInterface, EP_VIDEO_OUT)
            ?: throw IllegalStateException("Missing video output endpoint")

        try {
            require(deviceConnection.claimInterface(iapInterface, true)) {
                "Could not claim interface 0"
            }
            require(deviceConnection.claimInterface(videoActiveInterface, true)) {
                "Could not claim interface 1"
            }
            require(deviceConnection.setInterface(videoActiveInterface)) {
                "Could not switch the scope into streaming mode"
            }

            drainHeartbeat(deviceConnection, iapIn)
            clearHalt(deviceConnection, videoOut)
            bulkWrite(deviceConnection, iapOut, MAGIC_INIT, "magic init")
            bulkWrite(deviceConnection, videoOut, CONNECT_CMD, "connect command")

            Thread.sleep(300)
            Log.i(TAG, "Streaming started for ${describeDevice(device)}")
            readFrames(deviceConnection, videoIn, token)

            videoIdleInterface?.let { deviceConnection.setInterface(it) }
        } finally {
            Log.i(TAG, "Closing scope ${describeDevice(device)}")
            runCatching { videoIdleInterface?.let { deviceConnection.setInterface(it) } }
            runCatching { deviceConnection.releaseInterface(videoActiveInterface) }
            runCatching { deviceConnection.releaseInterface(iapInterface) }
            runCatching { deviceConnection.close() }
            connection = null
        }
    }

    private fun readFrames(
        deviceConnection: UsbDeviceConnection,
        videoIn: UsbEndpoint,
        token: Int
    ) {
        val assembler = FrameAssembler()
        val readBuffer = ByteArray(READ_BUFFER_SIZE)
        var lastStatsAt = System.currentTimeMillis()
        var framesSinceStats = 0
        var fps = 0

        postStatus("Streaming", "Waiting for the first complete frame")

        while (!stopRequested.get() && token == sessionToken.get()) {
            val bytesRead = deviceConnection.bulkTransfer(
                videoIn,
                readBuffer,
                readBuffer.size,
                USB_TIMEOUT_MS
            )

            if (bytesRead < 0) {
                continue
            }

            val completed = assembler.pushPacket(readBuffer, bytesRead)
            if (completed.isEmpty()) {
                continue
            }

            for (frame in completed) {
                framesSinceStats += 1
                val now = System.currentTimeMillis()
                if (now - lastStatsAt >= 1_000) {
                    fps = framesSinceStats
                    framesSinceStats = 0
                    lastStatsAt = now
                    Log.d(
                        TAG,
                        "Streaming fps=$fps frameId=${frame.frameId} camera=${frame.cameraNum} bytes=${frame.jpeg.size}"
                    )
                }

                val bitmap = BitmapFactory.decodeByteArray(frame.jpeg, 0, frame.jpeg.size)
                val previewFrame = PreviewFrame(
                    frameId = frame.frameId,
                    cameraNum = frame.cameraNum,
                    buttonPressed = frame.buttonPressed,
                    jpeg = frame.jpeg,
                    bitmap = bitmap,
                    fps = fps
                )
                postFrame(previewFrame)
            }
        }
    }

    private fun drainHeartbeat(deviceConnection: UsbDeviceConnection, heartbeatIn: UsbEndpoint) {
        val heartbeatBuffer = ByteArray(512)
        repeat(HEARTBEAT_DRAIN_LIMIT) {
            val read = deviceConnection.bulkTransfer(
                heartbeatIn,
                heartbeatBuffer,
                heartbeatBuffer.size,
                HEARTBEAT_TIMEOUT_MS
            )
            if (read < 0) {
                return
            }
        }
    }

    private fun clearHalt(deviceConnection: UsbDeviceConnection, endpoint: UsbEndpoint) {
        val requestType = UsbConstants.USB_DIR_OUT or
            UsbConstants.USB_TYPE_STANDARD or
            USB_RECIPIENT_ENDPOINT
        deviceConnection.controlTransfer(
            requestType,
            0x01,
            0,
            endpoint.address,
            null,
            0,
            USB_TIMEOUT_MS
        )
    }

    private fun bulkWrite(
        deviceConnection: UsbDeviceConnection,
        endpoint: UsbEndpoint,
        payload: ByteArray,
        label: String
    ) {
        val written = deviceConnection.bulkTransfer(endpoint, payload, payload.size, USB_TIMEOUT_MS)
        require(written == payload.size) {
            "Short write while sending $label ($written/${payload.size})"
        }
    }

    private fun logInterfaces(device: UsbDevice) {
        for (index in 0 until device.interfaceCount) {
            val usbInterface = device.getInterface(index)
            Log.i(
                TAG,
                "Interface[$index] id=${usbInterface.id} alt=${usbInterface.alternateSetting} endpoints=${usbInterface.endpointCount} name=${usbInterface.name}"
            )
            for (endpointIndex in 0 until usbInterface.endpointCount) {
                val endpoint = usbInterface.getEndpoint(endpointIndex)
                Log.i(
                    TAG,
                    "  Endpoint[$endpointIndex] address=0x${endpoint.address.toString(16)} type=${endpoint.type} dir=${endpoint.direction} maxPacket=${endpoint.maxPacketSize}"
                )
            }
        }
    }

    private fun findInterface(device: UsbDevice, interfaceId: Int, alternateSetting: Int): UsbInterface? {
        for (index in 0 until device.interfaceCount) {
            val candidate = device.getInterface(index)
            if (candidate.id == interfaceId && candidate.alternateSetting == alternateSetting) {
                return candidate
            }
        }
        return null
    }

    private fun findEndpoint(usbInterface: UsbInterface, address: Int): UsbEndpoint? {
        for (index in 0 until usbInterface.endpointCount) {
            val endpoint = usbInterface.getEndpoint(index)
            if (endpoint.address == address) {
                return endpoint
            }
        }
        return null
    }

    private fun describeDevice(device: UsbDevice): String {
        return "VID:%04x PID:%04x".format(device.vendorId, device.productId)
    }

    private fun postStatus(title: String, detail: String) {
        mainHandler.post { callback.onStatus(title, detail) }
    }

    private fun postFrame(frame: PreviewFrame) {
        mainHandler.post { callback.onFrame(frame) }
    }

    private fun postError(message: String) {
        Log.e(TAG, message)
        mainHandler.post { callback.onError(message) }
    }

    companion object {
        private const val TAG = "AnyScopeViewer"
    }
}
