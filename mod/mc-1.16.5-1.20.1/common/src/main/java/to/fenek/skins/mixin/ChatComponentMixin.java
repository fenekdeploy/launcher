package to.fenek.skins.mixin;

import to.fenek.skins.game.SafeLine;
import to.fenek.skins.game.ShotLine;
import to.fenek.skins.shot.Shots;
import net.minecraft.client.gui.components.ChatComponent;
import net.minecraft.network.chat.Component;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.ModifyVariable;

/**
 * Each line goes through the safe chat on its way into the chat, and the screenshot
 * line gets [Copy] and [To a friend], only where the screen's click hook (ScreenClickMixin) has
 * its method too: 1.16 and later. From 1.19.1 a player's line comes straight to the
 * addMessage that also takes its signature and tag.
 */
@Mixin(ChatComponent.class)
abstract class ChatComponentMixin {
    @Shadow
    public abstract void addMessage(Component message);

    @ModifyVariable(method = "addMessage(Lnet/minecraft/network/chat/Component;)V", at = @At("HEAD"), argsOnly = true)
    private Component fenekskins$shot(Component message) {
        // The words first: the game's own screenshot line then passes the safe chat as it is.
        if (ShotLine.clickable()) {
            Shots.hooked();
            message = ShotLine.line(message, this::addMessage);
        }
        return SafeLine.system(message);
    }

    @ModifyVariable(
            method = "addMessage(Lnet/minecraft/network/chat/Component;Lnet/minecraft/network/chat/MessageSignature;Lnet/minecraft/client/GuiMessageTag;)V",
            at = @At("HEAD"), argsOnly = true, require = 0)
    private Component fenekskins$safe(Component message) {
        return SafeLine.player(message);
    }
}
