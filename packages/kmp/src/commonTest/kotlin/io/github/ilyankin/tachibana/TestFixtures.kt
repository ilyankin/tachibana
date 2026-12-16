package io.github.ilyankin.tachibana

internal expect fun createTempDirectory(prefix: String): String
internal expect fun deleteDirectoryRecursively(path: String)

/**
 * Minimal pure-Kotlin STORED ZIP writer so `commonTest` runs identical Yomitan archive tests on
 * JVM, Android, and iOS Simulator without platform-specific ZIP libraries.
 */
internal fun buildTestYomitanZip(title: String = "DemoDict", revision: String = "rev-1"): ByteArray {
    val files = listOf(
        "index.json" to """{"title":"$title","format":3,"revision":"$revision","sequenced":true}""".encodeToByteArray(),
        "tag_bank_1.json" to """[["v1","partOfSpeech",1,"Ichidan verb",0]]""".encodeToByteArray(),
        "term_bank_1.json" to """[
            ["食べる","たべる","v1","v1",10,["to eat"],1,""],
            ["猫","ねこ","n","",5,["cat"],2,""]
        ]""".encodeToByteArray(),
        "styles.css" to ".entry { color: black; }".encodeToByteArray(),
    )
    return buildStoredZip(files)
}

private fun buildStoredZip(entries: List<Pair<String, ByteArray>>): ByteArray {
    val body = mutableListOf<Byte>()
    val central = mutableListOf<Byte>()

    fun MutableList<Byte>.putU16(v: Int) {
        add((v and 0xFF).toByte())
        add(((v ushr 8) and 0xFF).toByte())
    }

    fun MutableList<Byte>.putU32(v: Long) {
        add((v and 0xFF).toByte())
        add(((v ushr 8) and 0xFF).toByte())
        add(((v ushr 16) and 0xFF).toByte())
        add(((v ushr 24) and 0xFF).toByte())
    }

    fun MutableList<Byte>.putBytes(bytes: ByteArray) {
        for (b in bytes) add(b)
    }

    for ((name, data) in entries) {
        val nameBytes = name.encodeToByteArray()
        val crc = crc32(data)
        val localOffset = body.size.toLong()

        // Local file header
        body.putU32(0x04034b50L)
        body.putU16(20) // version needed
        body.putU16(0) // flags
        body.putU16(0) // method: STORE
        body.putU16(0) // mod time
        body.putU16(0) // mod date
        body.putU32(crc)
        body.putU32(data.size.toLong())
        body.putU32(data.size.toLong())
        body.putU16(nameBytes.size)
        body.putU16(0) // extra len
        body.putBytes(nameBytes)
        body.putBytes(data)

        // Central directory header
        central.putU32(0x02014b50L)
        central.putU16(20) // version made by
        central.putU16(20) // version needed
        central.putU16(0) // flags
        central.putU16(0) // method: STORE
        central.putU16(0) // mod time
        central.putU16(0) // mod date
        central.putU32(crc)
        central.putU32(data.size.toLong())
        central.putU32(data.size.toLong())
        central.putU16(nameBytes.size)
        central.putU16(0) // extra len
        central.putU16(0) // comment len
        central.putU16(0) // disk start
        central.putU16(0) // internal attrs
        central.putU32(0) // external attrs
        central.putU32(localOffset)
        central.putBytes(nameBytes)
    }

    val centralOffset = body.size.toLong()
    val centralSize = central.size.toLong()
    body.addAll(central)

    // End of central directory record
    body.putU32(0x06054b50L)
    body.putU16(0) // disk number
    body.putU16(0) // start disk
    body.putU16(entries.size)
    body.putU16(entries.size)
    body.putU32(centralSize)
    body.putU32(centralOffset)
    body.putU16(0) // comment len

    return body.toByteArray()
}

private fun crc32(bytes: ByteArray): Long {
    var crc = 0xFFFFFFFFL
    for (b in bytes) {
        crc = crc xor (b.toLong() and 0xFFL)
        repeat(8) {
            crc = if ((crc and 1L) != 0L) {
                (crc ushr 1) xor 0xEDB88320L
            } else {
                crc ushr 1
            }
        }
    }
    return (crc xor 0xFFFFFFFFL) and 0xFFFFFFFFL
}
