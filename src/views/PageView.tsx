import { useEffect, useState } from "react";
import { pageImage, type OpenDocument } from "../backend";
import type { Strings } from "../strings";

const unknownCharacter = "\uFFFD";

type Props = { document: OpenDocument; index: number; text: Strings };

// Give this a new key for each page, so that an old image never stays beside new text.
export function PageView({ document, index, text }: Props) {
  const page = document.pages[index];
  return (
    <div className="page">
      <section>
        <h3>{text.originalPage}</h3>
        <PageImage document={document.id} index={index} text={text} />
      </section>
      <section>
        <h3>{text.extractedText}</h3>
        {page.hasHiddenText && <p className="note">{text.hiddenText}</p>}
        {page.lines.length === 0 ? (
          <p className="note">{text.noText}</p>
        ) : (
          <>
            {text.notTranslated && <p className="note">{text.notTranslated}</p>}
            <p className="note">{text.compareWithPage}</p>
            {page.lines.some((line) => line.includes(unknownCharacter)) && (
              <p className="note">{text.unknownCharacter}</p>
            )}
            {/* Source documents are in English, whatever language the app uses. */}
            <div className="lines" lang="en">
              {page.lines.map((line, number) => (
                <p key={number}>{line}</p>
              ))}
            </div>
          </>
        )}
      </section>
    </div>
  );
}

type ImageProps = { document: number; index: number; text: Strings };

function PageImage({ document, index, text }: ImageProps) {
  const [url, setUrl] = useState<string>();
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let current = true;
    let created: string | undefined;
    pageImage(document, index).then(
      (image) => {
        if (!current) return;
        created = URL.createObjectURL(image);
        setUrl(created);
      },
      () => current && setFailed(true),
    );
    return () => {
      current = false;
      if (created) URL.revokeObjectURL(created);
    };
  }, [document, index]);

  if (failed) return <p role="alert">{text.pageImageFailed}</p>;
  if (!url) return <p role="status">{text.opening}</p>;
  return <img src={url} alt={text.originalPage} />;
}
