import React from 'react';
import { ArrowLeft, BookOpen, Download, Play, Sparkles } from 'lucide-react';
import { useI18n } from '../i18n/I18nContext';

export const NotFoundPage: React.FC = () => {
  const { navigate, pathFor, subPath, lang } = useI18n();
  const isTr = lang === 'tr';

  return (
    <div className="container page-pad">
      <div className="card" style={{ maxWidth: 680, margin: '36px auto', padding: 32 }}>
        <div className="kicker-dot" style={{ marginBlockEnd: 12 }}>
          HTTP 404 · PAGE NOT FOUND
        </div>
        <h1 className="editorial-h2" style={{ marginBlockEnd: 10 }}>
          {isTr ? 'Bu sayfa bulunamadı.' : 'This page could not be found.'}
        </h1>
        <p className="editorial-p" style={{ marginBlockEnd: 20 }}>
          {isTr
            ? `Aradığınız yol (${subPath}) ammqr.org üzerinde mevcut değil veya taşınmış olabilir.`
            : `The requested path (${subPath}) does not exist on ammqr.org or may have moved.`}
        </p>

        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 10 }}>
          <a
            href={pathFor('/')}
            className="btn btn-primary"
            onClick={(e) => {
              e.preventDefault();
              navigate('/');
            }}
          >
            <ArrowLeft size={14} /> {isTr ? 'Ana Sayfaya Dön' : 'Back to Home'}
          </a>
          <a
            href={pathFor('/download')}
            className="btn btn-ghost"
            onClick={(e) => {
              e.preventDefault();
              navigate('/download');
            }}
          >
            <Download size={14} /> {isTr ? 'ISO İndir' : 'Download ISO'}
          </a>
          <a
            href={pathFor('/try')}
            className="btn btn-ghost"
            onClick={(e) => {
              e.preventDefault();
              navigate('/try');
            }}
          >
            <Play size={14} /> {isTr ? 'Canlı Dene' : 'Try Live OS'}
          </a>
          <a
            href={pathFor('/releases')}
            className="btn btn-ghost"
            onClick={(e) => {
              e.preventDefault();
              navigate('/releases');
            }}
          >
            <Sparkles size={14} /> {isTr ? 'Sürüm Notları' : 'Release Notes'}
          </a>
          <a
            href={pathFor('/docs')}
            className="btn btn-ghost"
            onClick={(e) => {
              e.preventDefault();
              navigate('/docs');
            }}
          >
            <BookOpen size={14} /> {isTr ? 'Belgeler' : 'Docs'}
          </a>
        </div>
      </div>
    </div>
  );
};
