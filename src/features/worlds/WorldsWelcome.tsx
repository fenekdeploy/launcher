import { useId } from 'react';
import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import { Icon, type IconName } from '../../components/Icon';
import { onPhone } from '../../lib/phone';
import { numberLocale, strings } from '../../lib/strings';
import styles from './Worlds.module.css';
import { WorldsHero } from './WorldsHero';

interface Props {
  onCreate: () => void;
  onCode: () => void;
}

/**
 * Worlds with no room yet (variant 1 of the Worlds board): what worlds with
 * friends are, the two ways in, and the three steps.
 */
export function WorldsWelcome({ onCreate, onCode }: Props) {
  const t = strings.worlds.welcome;
  const titleId = useId();
  const phone = onPhone();
  const steps: { icon: IconName; title: string; text: string }[] = phone
    ? [
        { icon: 'play', title: t.openTitle, text: t.openText },
        { icon: 'send', title: t.callTitle, text: t.callText },
        { icon: 'users', title: t.playTitle, text: t.phonePlayText },
      ]
    : [
        { icon: 'plus', title: t.createTitle, text: t.createText },
        { icon: 'send', title: t.inviteTitle, text: t.inviteText },
        { icon: 'play', title: t.playTitle, text: t.playText },
      ];
  return (
    <div className={styles.welcome}>
      <section className={styles.hero} aria-labelledby={titleId}>
        <div className={styles.heroPicture}>
          <WorldsHero />
        </div>
        <div className={styles.heroText}>
          <h3 id={titleId} className={styles.heroTitle}>
            {t.title}
          </h3>
          <p className={styles.heroLead}>{phone ? t.phoneText : t.text}</p>
          <div className={styles.heroActions}>
            {!phone && (
              <span className={styles.withTip}>
                <Button variant="primary" onClick={onCreate}>
                  <Icon name="plus" size={18} />
                  {strings.worlds.create}
                </Button>
                <HelpTip label={strings.worlds.create}>{strings.worlds.tip.mods}</HelpTip>
              </span>
            )}
            <Button variant={phone ? 'primary' : 'secondary'} onClick={onCode}>
              <Icon name="key" size={18} />
              {strings.worlds.joinByCode}
            </Button>
          </div>
        </div>
      </section>
      <ol className={styles.steps} aria-label={phone ? t.phoneSteps : t.steps}>
        {steps.map((step, index) => (
          <li key={step.icon} className={styles.step}>
            <span className={styles.stepIcon} aria-hidden="true">
              <Icon name={step.icon} size={20} />
            </span>
            <span className={styles.stepText}>
              {/* The number leads the title, as on Earn, not a line above it. */}
              <span className={styles.stepTitle}>
                {(index + 1).toLocaleString(numberLocale())}. {step.title}
              </span>
              <span className={styles.stepDetail}>{step.text}</span>
            </span>
          </li>
        ))}
      </ol>
    </div>
  );
}
