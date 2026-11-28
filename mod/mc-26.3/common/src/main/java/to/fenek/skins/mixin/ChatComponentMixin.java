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
 * The screenshot line gets [Copy] and [To a friend] on its way into the chat, in 1.21.11. Its
 * own Mixin config, fenekskins.chat.mixins.json, which only 1.21.11's jars name: 26.x adds
 * the game's own lines through another method (ChatComponentClientMixin). Its config and the
 * click hook's are both required, so the words come only with the click hook in.
 */
@Mixin(ChatComponent.class)
abstract class ChatComponentMixin {
    @Shadow
    public abstract void addMessage(Component message);

    @ModifyVariable(method = "addMessage(Lnet/minecraft/network/chat/Component;)V", at = @At("HEAD"), argsOnly = true)
    private Component fenekskins$shot(Component message) {
        Shots.hooked();
        SafeLine.systemNext();
        return ShotLine.line(message, this::addMessage);
    }

    /**
     * The safe chat: every line, a player's or the server's, comes through here.
     * Not required, so a release that names it otherwise still starts.
     */
    @ModifyVariable(
            method = "addMessage(Lnet/minecraft/network/chat/Component;Lnet/minecraft/network/chat/MessageSignature;Lnet/minecraft/client/GuiMessageTag;)V",
            at = @At("HEAD"), argsOnly = true, require = 0)
    private Component fenekskins$safe(Component message) {
        return SafeLine.filter(message, SafeLine.takePlayer());
    }
}
