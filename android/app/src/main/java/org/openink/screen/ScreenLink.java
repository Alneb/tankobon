package org.openink.screen;

/** The way to the ROM's screen service. */
interface ScreenLink {
    enum Sent {
        DONE,
        /** The service is there but did not do it. */
        REFUSED,
        /** The service is gone; the link is of no more use. */
        GONE
    }

    Sent send(ScreenCall call);
}
