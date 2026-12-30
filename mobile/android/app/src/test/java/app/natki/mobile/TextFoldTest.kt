package app.natki.mobile

import app.natki.mobile.core.TextFold
import org.junit.Assert.assertEquals
import org.junit.Test

class TextFoldTest {
    @Test
    fun foldsCaseAndVietnameseMarks() {
        assertEquals("ke say tinh dem khuya", TextFold.normalizeVi("Kẻ Say Tình Đêm Khuya"))
    }
}
