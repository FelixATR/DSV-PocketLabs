package com.felixatr.dsvpocketlabs

import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

object FirmwareManager {
    private const val UPSTREAM_BASE =
        "https://raw.githubusercontent.com/DreamSourceLab/DSView/master/DSView/res"

    private val EXPECTED = mapOf(
        "DSLogicU3Pro16.bin" to "0ae5a6e52eb9d6db27c3591d3d0df5c34c48c8509d25c65c6ea1f008f622a56e",
        "DSCopeU3P100.bin" to "13fb46a1315b48948fac24df27e6de9330fa1add3182c41a3c1dccff49b4a76a",
    )

    fun allVerified(fwDir: File): Boolean =
        EXPECTED.all { (name, expectedSha) ->
            val file = File(fwDir, name)
            file.isFile && sha256Hex(file).equals(expectedSha, ignoreCase = true)
        }

    fun downloadAndVerifyAll(fwDir: File): Result<Unit> = runCatching {
        if (!fwDir.exists()) fwDir.mkdirs()

        for ((name, expectedSha) in EXPECTED) {
            val target = File(fwDir, name)
            if (target.isFile && sha256Hex(target).equals(expectedSha, ignoreCase = true)) {
                continue
            }

            val tmp = File(fwDir, "$name.tmp")
            val conn = (URL("$UPSTREAM_BASE/$name").openConnection() as HttpURLConnection).apply {
                connectTimeout = 15_000
                readTimeout = 30_000
            }
            try {
                if (conn.responseCode !in 200..299) {
                    error("HTTP ${conn.responseCode} downloading $name")
                }
                conn.inputStream.use { input ->
                    tmp.outputStream().use { output -> input.copyTo(output) }
                }
            } finally {
                conn.disconnect()
            }

            val actual = sha256Hex(tmp)
            if (!actual.equals(expectedSha, ignoreCase = true)) {
                tmp.delete()
                error("SHA-256 mismatch for $name (got $actual)")
            }
            if (target.exists()) target.delete()
            if (!tmp.renameTo(target)) {
                error("Failed moving verified firmware $name into place")
            }
        }
    }

    private fun sha256Hex(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buf = ByteArray(16_384)
            while (true) {
                val n = input.read(buf)
                if (n <= 0) break
                digest.update(buf, 0, n)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }
}
