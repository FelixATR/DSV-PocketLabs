package com.felixatr.dsvpocketlabs

object NativeBridge {
    init {
        System.loadLibrary("dsv_pocketlabs")
    }

    external fun startServer(webDir: String, firmwareDir: String, port: Int): Boolean
    external fun attachUsbDevice(
        deviceId: String,
        productId: Int,
        rawFd: Int,
        isSuperSpeed: Boolean
    ): Boolean

    external fun detachUsbDevice(deviceId: String): Boolean
}
