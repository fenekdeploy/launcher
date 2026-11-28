import { Fragment, useId, useState } from 'react';
import type { ModsReview, ModsReviewThings } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import catalog from './Catalog.module.css';
import { PictureDialog, type Picture } from './ProjectDescription';
import styles from './Project.module.css';
import { reviewParts, type Shot } from './reviewParts';

/**
 * Our review of a project, laid out as the site lays it out: its short words,
 * the contents, then each section with its pictures right after the claim they show,
 * its tables of the mod's things, and the bot's numbers. Pictures open at full size.
 * Text stays text: the claims are never read as markup.
 */
export function ProjectReview({ review }: { review: ModsReview }) {
  const t = strings.mods.project;
  const id = useId();
  const [open, setOpen] = useState<number | null>(null);
  const sectionParts = review.sections.map((section) =>
    reviewParts(section.claims.length, section.pictures),
  );
  // Every picture of the review in the order shown, for the full-size view's arrows.
  const shown: Shot[] = sectionParts.flatMap((parts) => parts.flatMap((part) => part.pictures));
  const pictures: Picture[] = shown.map((p) => ({
    thumb: p.thumb,
    full: p.anim ?? p.full,
    title: '',
    description: p.caption,
  }));
  const headingId = (index: number) => `${id}-r-${String(index + 1)}`;
  return (
    // Reviews are written in left-to-right languages: in a right-to-left interface the
    // text keeps its own direction.
    <div className={styles.review} lang={review.lang} dir="ltr">
      <p className={styles.reviewLead}>{review.summary}</p>
      {/* The contents open the review, every section a link (owner, 2026-11-11). */}
      {review.sections.length >= 2 && (
        <nav className={styles.reviewContents} aria-labelledby={`${id}-c`}>
          <p id={`${id}-c`} className={styles.hint}>
            {t.reviewContents}
          </p>
          <ol>
            {review.sections.map((section, index) => (
              <li key={index}>
                <button
                  type="button"
                  className={catalog.linkButton}
                  onClick={() => {
                    document
                      .getElementById(headingId(index))
                      ?.scrollIntoView({ block: 'start', behavior: 'smooth' });
                  }}
                >
                  {section.heading}
                </button>
              </li>
            ))}
          </ol>
        </nav>
      )}
      {review.sections.map((section, index) => (
        <section key={index} className={styles.reviewSection} aria-labelledby={headingId(index)}>
          <h4 id={headingId(index)} className={styles.reviewHeading} tabIndex={-1}>
            {section.heading}
          </h4>
          {(sectionParts[index] ?? []).map((part) => (
            <Fragment key={part.from}>
              {section.list ? (
                <ul className={styles.reviewList}>
                  {section.claims.slice(part.from, part.to).map((claim, k) => (
                    <li key={part.from + k}>
                      {claim.lead ? <strong>{claim.text}</strong> : claim.text}
                    </li>
                  ))}
                </ul>
              ) : (
                <p className={styles.reviewText}>
                  {section.claims.slice(part.from, part.to).map((claim, k) => (
                    <Fragment key={part.from + k}>
                      {k > 0 && ' '}
                      {claim.lead ? <strong>{claim.text}</strong> : claim.text}
                    </Fragment>
                  ))}
                </p>
              )}
              {part.pictures.length > 0 && (
                <ul className={styles.reviewShots}>
                  {part.pictures.map((picture, k) => {
                    const at = shown.indexOf(picture);
                    // A picture alone, or the first of an odd number, takes the row
                    // (owner, 2026-11-22); the rest go in pairs.
                    const wide = k === 0 && part.pictures.length % 2 === 1;
                    return (
                      <li key={picture.full} className={wide ? styles.reviewWide : undefined}>
                        <figure className={styles.reviewShot}>
                          <button
                            type="button"
                            className={styles.thumb}
                            aria-label={t.pictureNamed({
                              index: at + 1,
                              count: pictures.length,
                              title: picture.caption,
                            })}
                            onClick={() => {
                              setOpen(at);
                            }}
                          >
                            <img
                              src={picture.anim ?? (wide ? picture.full : picture.thumb)}
                              alt=""
                              loading="lazy"
                              referrerPolicy="no-referrer"
                            />
                          </button>
                          <figcaption className={styles.hint}>{picture.caption}</figcaption>
                        </figure>
                      </li>
                    );
                  })}
                </ul>
              )}
            </Fragment>
          ))}
          {section.tables.map((table) => (
            <ThingsTable key={table.id} table={table} />
          ))}
          {index === review.tableAt && review.table.length > 0 && (
            <div className={styles.reviewTableBox}>
              <table className={styles.reviewTable}>
                <caption className={styles.hint}>{t.reviewTable}</caption>
                <thead>
                  <tr>
                    <th scope="col">{t.reviewTableWhat}</th>
                    <th scope="col">{t.reviewTablePlain}</th>
                    <th scope="col">{t.reviewTableWith}</th>
                    <th scope="col">{t.reviewTableChange}</th>
                  </tr>
                </thead>
                <tbody>
                  {review.table.map((row, i) =>
                    // A row the same for both plays (the graphics card, how the game was
                    // set up): one text across the row.
                    row.plain === row.with && !row.change ? (
                      <tr key={i}>
                        <th scope="row">{row.label}</th>
                        <td colSpan={3} className={styles.reviewWhole}>
                          {row.plain}
                        </td>
                      </tr>
                    ) : (
                      <tr key={i}>
                        <th scope="row">{row.label}</th>
                        <td>{row.plain}</td>
                        <td>{row.with}</td>
                        <td
                          className={
                            !row.clear
                              ? styles.muted
                              : row.tone === 'better'
                                ? styles.better
                                : row.tone === 'worse'
                                  ? styles.worse
                                  : undefined
                          }
                        >
                          {row.change}
                        </td>
                      </tr>
                    ),
                  )}
                </tbody>
              </table>
            </div>
          )}
        </section>
      ))}
      {open !== null && (
        <PictureDialog
          pictures={pictures}
          index={open}
          onIndex={setOpen}
          onClose={() => {
            setOpen(null);
          }}
        />
      )}
    </div>
  );
}

/** A table of the mod's things (its food, tools, mobs…): the plain game's rows in grey,
 * for comparison. */
function ThingsTable({ table }: { table: ModsReviewThings }) {
  const t = strings.mods.project;
  return (
    <div className={styles.reviewTableBox}>
      <table className={[styles.reviewTable, styles.reviewThings].join(' ')}>
        <caption className={styles.hint}>
          {table.title}
          {table.rows.some((r) => r.plain) && ` · ${t.reviewThingsPlain}`}
        </caption>
        <thead>
          <tr>
            {table.columns.map((column, k) => (
              <th key={k} scope="col">
                {column}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {table.rows.map((row, k) => (
            <tr key={k} className={row.plain ? styles.muted : undefined}>
              {row.cells.map((cell, n) =>
                n === 0 ? (
                  <th key={n} scope="row">
                    {cell}
                  </th>
                ) : (
                  <td key={n} data-label={table.columns[n]}>
                    {cell}
                  </td>
                ),
              )}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
