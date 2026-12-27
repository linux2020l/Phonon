package org.phonon.ui

import kotlin.test.Test
import kotlin.test.assertEquals

class PlaceTest {
    @Test
    fun wordsAndBack() {
        for (p in listOf(Place(50.4501, 30.5234, 12), Place(-33.85678, -151.21529, 1), Place(0.0, 180.0), Place(90.0, -0.5, 30)))
            assertEquals(p, Place.of(p.words), p.words)
        assertEquals("geo:50.45010,30.52340;u=12", Place(50.4501, 30.5234, 12).words)
        assertEquals("https://www.openstreetmap.org/?mlat=50.45010&mlon=30.52340#map=16/50.45010/30.52340", Place(50.4501, 30.5234, 12).page)
        // another program's: an error with a fraction, fewer decimals
        assertEquals(Place(50.0, 30.5, 7), Place.of(" geo:50,30.5;u=7.5 "))
    }

    /** From the air: anything else stays a message. */
    @Test
    fun notAPlace() {
        for (w in listOf("", "geo:", "geo:91,30", "geo:50,181", "geo:50.1", "I am at geo:50.1,30.2", "geo:50.1,30.2?q=shop", "geo:NaN,1", "geo:1e2,3", "geo:50.1,30.2;u=" + "9".repeat(60)))
            assertEquals(null, Place.of(w), w)
    }

    /** One degree of latitude is 111.2 km; London to Paris is 344 km to the south-east (148 degrees). */
    @Test
    fun howFarAndWhere() {
        val (london, paris) = Place(51.5074, -0.1278) to Place(48.8566, 2.3522)
        assertEquals(111.2, Place(10.0, 20.0).metres(Place(11.0, 20.0)) / 1000, 0.1)
        assertEquals(343.6, london.metres(paris) / 1000, 1.0)
        assertEquals(148, london.bearing(paris))
        assertEquals(listOf(0, 90, 180, 270), listOf(Place(1.0, 0.0), Place(0.0, 1.0), Place(-1.0, 0.0), Place(0.0, -1.0)).map { Place(0.0, 0.0).bearing(it) })
        // (over the line where the longitude jumps)
        assertEquals(22.2, Place(0.0, 179.9).metres(Place(0.0, -179.9)) / 1000, 0.1)
        assertEquals("0 ${tr("m")}, ${tr("N")} (0°)", Place.way(london, london))
        assertEquals("344 ${tr("km")}, ${tr("SE")} (148°)", Place.way(london, paris))
    }
}
