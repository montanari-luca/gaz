package com.ardia.design

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.clearAndSetSemantics

@Composable
fun ArdiaLogoMark(modifier: Modifier = Modifier, outline: Boolean = true) {
    Image(
        painter = painterResource(if (outline) R.drawable.logo_mark else R.drawable.logo_mark_plain),
        contentDescription = null,
        modifier = modifier.aspectRatio(1f).clearAndSetSemantics {},
        contentScale = ContentScale.Fit,
    )
}
