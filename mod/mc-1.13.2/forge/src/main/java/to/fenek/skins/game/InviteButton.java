package to.fenek.skins.game;

import to.fenek.skins.invite.Menu;
import net.minecraft.client.gui.GuiButton;

/** The button of {@link InviteMenu}, in this release's own names: 1.13.2. */
final class InviteButton extends GuiButton {
    InviteButton(String which, int x, int y, int width, int height) {
        super(InviteMenu.ID, x, y, width, height, Menu.text(which, SafeLine.lang()));
    }

    @Override
    public void onClick(double mouseX, double mouseY) {
        press();
    }

    private void press() {
        Menu.press(SafeLine.lang(), new Menu.Label() {
            @Override
            public void say(final String text) {
                // The answer comes on a thread of its own; the button is the game's.
                SafeLine.later(new Runnable() {
                    @Override
                    public void run() {
                        displayString = text;
                    }
                });
            }
        });
    }
}
