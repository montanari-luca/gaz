package com.ardia.android.telemetry

object NativeTelemetry {
    fun count(field: Counted) = Unit

    fun countPublic(field: Counted?, isPrivate: Boolean) = Unit

    fun window(): Long? = null

    fun countIn(field: Counted, opened: Long?) = Unit
}
