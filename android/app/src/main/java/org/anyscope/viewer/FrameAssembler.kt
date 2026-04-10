package org.anyscope.viewer

import java.io.ByteArrayOutputStream

private const val USB_HEADER_LEN = 5
private const val CAMERA_HEADER_LEN = 7
private const val HEADER_LEN = USB_HEADER_LEN + CAMERA_HEADER_LEN
private const val PACKET_MAGIC = 0xBBAA
private const val JPEG_SOI_0 = 0xFF
private const val JPEG_SOI_1 = 0xD8
private const val JPEG_EOI_0 = 0xFF
private const val JPEG_EOI_1 = 0xD9

data class FrameJpeg(
    val frameId: Int,
    val cameraNum: Int,
    val buttonPressed: Boolean,
    val jpeg: ByteArray
)

class FrameAssembler {
    private data class CurrentFrame(
        val frameId: Int,
        val cameraNum: Int,
        var buttonPressed: Boolean,
        val buffer: ByteArrayOutputStream = ByteArrayOutputStream()
    )

    private var current: CurrentFrame? = null
    private var discardNextValidFrame = true

    fun pushPacket(packet: ByteArray, length: Int): List<FrameJpeg> {
        if (length < HEADER_LEN) {
            return emptyList()
        }

        val magic = littleEndianU16(packet[0], packet[1])
        if (magic != PACKET_MAGIC) {
            return emptyList()
        }

        val cameraId = packet[2].toInt() and 0xFF
        if (cameraId != 7 && cameraId != 11) {
            return emptyList()
        }

        val payloadLength = littleEndianU16(packet[3], packet[4])
        val declaredTotal = USB_HEADER_LEN + payloadLength
        if (declaredTotal > length) {
            return emptyList()
        }

        val frameId = packet[5].toInt() and 0xFF
        val cameraNum = packet[6].toInt() and 0xFF
        val rawFlags = packet[7].toInt() and 0xFF
        val buttonPressed = rawFlags and 0b0000_0010 != 0
        val reservedFlags = rawFlags ushr 2

        if (cameraNum >= 2 || reservedFlags != 0) {
            current = null
            return emptyList()
        }

        val completed = mutableListOf<FrameJpeg>()

        if (current != null && current?.frameId != frameId) {
            finishCurrent()?.let(completed::add)
        }

        val startNew = current == null ||
            current?.frameId != frameId ||
            current?.cameraNum != cameraNum

        if (startNew) {
            current = CurrentFrame(
                frameId = frameId,
                cameraNum = cameraNum,
                buttonPressed = buttonPressed
            )
        } else {
            current?.buttonPressed = current?.buttonPressed == true || buttonPressed
        }

        current?.let { active ->
            appendPayload(active, packet, declaredTotal)
            val bytes = active.buffer.toByteArray()
            val eoiOffset = findMarker(bytes, JPEG_EOI_0, JPEG_EOI_1)
            if (eoiOffset >= 0) {
                val truncated = bytes.copyOf(eoiOffset + 2)
                active.buffer.reset()
                active.buffer.write(truncated)
            }
        }

        val currentBytes = current?.buffer?.toByteArray()
        if (currentBytes != null && looksLikeJpeg(currentBytes)) {
            finishCurrent()?.let(completed::add)
        }

        return completed
    }

    fun finish(): FrameJpeg? = finishCurrent()

    private fun finishCurrent(): FrameJpeg? {
        val active = current ?: return null
        current = null

        val bytes = active.buffer.toByteArray()
        if (!looksLikeJpeg(bytes)) {
            return null
        }

        if (discardNextValidFrame) {
            discardNextValidFrame = false
            return null
        }

        return FrameJpeg(
            frameId = active.frameId,
            cameraNum = active.cameraNum,
            buttonPressed = active.buttonPressed,
            jpeg = bytes
        )
    }

    private fun appendPayload(current: CurrentFrame, packet: ByteArray, declaredTotal: Int) {
        val payload = packet.copyOfRange(HEADER_LEN, declaredTotal)
        if (current.buffer.size() == 0) {
            val soiOffset = findMarker(payload, JPEG_SOI_0, JPEG_SOI_1)
            if (soiOffset < 0) {
                return
            }
            current.buffer.write(payload, soiOffset, payload.size - soiOffset)
            return
        }

        current.buffer.write(payload)
    }

    private fun looksLikeJpeg(bytes: ByteArray): Boolean {
        return bytes.size >= 4 &&
            bytes[0].toInt() and 0xFF == JPEG_SOI_0 &&
            bytes[1].toInt() and 0xFF == JPEG_SOI_1 &&
            bytes[bytes.size - 2].toInt() and 0xFF == JPEG_EOI_0 &&
            bytes[bytes.size - 1].toInt() and 0xFF == JPEG_EOI_1
    }

    private fun findMarker(bytes: ByteArray, first: Int, second: Int): Int {
        for (index in 0 until bytes.size - 1) {
            if ((bytes[index].toInt() and 0xFF) == first &&
                (bytes[index + 1].toInt() and 0xFF) == second
            ) {
                return index
            }
        }
        return -1
    }

    private fun littleEndianU16(low: Byte, high: Byte): Int {
        return (low.toInt() and 0xFF) or ((high.toInt() and 0xFF) shl 8)
    }
}
