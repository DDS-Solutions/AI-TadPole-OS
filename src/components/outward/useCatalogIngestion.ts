/**
 * @docs ARCHITECTURE:UI
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / Outward / useCatalogIngestion
 * - **Primary Entrypoints**: `useCatalogIngestion`, `QbItem`, `UseCatalogIngestionOptions`, `IngestionType`
 *
 * ### 🔍 Debugging & Observability
 * - **Telemetry Targets**: `[useCatalogIngestion]`
 */

import React, { useState, useRef, useCallback } from 'react';
import { api_request } from '../../services/base_api_service';
import { scanForPii } from '../../utils/agent_card_compiler';
import { parseCsvText, type CatalogItem } from '../../utils/csv_parser';

export interface QbItem {
  Name?: string;
  title?: string;
  Item?: string;
  Type?: string;
  category?: string;
  UnitPrice?: number | string;
  price?: string;
}

export type IngestionType = 'csv' | 'qb' | 'pdf';

export interface UseCatalogIngestionOptions {
  onItemsIngested: (items: CatalogItem[]) => void;
  companyKey?: string;
  onCatalogImported?: () => void;
}

export function useCatalogIngestion({ onItemsIngested, companyKey, onCatalogImported }: UseCatalogIngestionOptions) {
  const [importStatus, setImportStatus] = useState<string | null>(null);
  const [isProcessing, setIsProcessing] = useState(false);
  const [activeIngestionType, setActiveIngestionType] = useState<IngestionType | null>(null);

  const csvInputRef = useRef<HTMLInputElement>(null);
  const qbInputRef = useRef<HTMLInputElement>(null);
  const pdfInputRef = useRef<HTMLInputElement>(null);

  const rejectIfPiiDetected = useCallback(
    (text: string, fileName: string, inputEl: HTMLInputElement): boolean => {
      const piiWarnings = scanForPii(text);
      if (piiWarnings.length === 0) return false;
      setImportStatus(
        `Blocked '${fileName}': sensitive PII/secrets detected (${piiWarnings.join(' ')}). Redact before importing.`
      );
      setIsProcessing(false);
      setActiveIngestionType(null);
      inputEl.value = '';
      return true;
    },
    []
  );

  const handleCsvFileChange = useCallback((e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;

    setIsProcessing(true);
    setActiveIngestionType('csv');
    const reader = new FileReader();
    reader.onload = async (event) => {
      const text = event.target?.result as string;
      if (rejectIfPiiDetected(text, file.name, e.target)) return;
      const parsedItems = parseCsvText(text);

      if (parsedItems.length > 0) {
        onItemsIngested(parsedItems);
        try {
          await api_request('/a2a/v1/catalog/import', {
            method: 'POST',
            body: JSON.stringify({ csv_content: text, ...(companyKey ? { company_key: companyKey } : {}) }),
          });
          setImportStatus(`Successfully ingested '${file.name}' with ${parsedItems.length} catalog items into gemma4 context & search tester.`);
          onCatalogImported?.();
        } catch (err: unknown) {
          const msg = err instanceof Error ? err.message : String(err);
          setImportStatus(`Parsed '${file.name}' locally (${parsedItems.length} items), but server sync failed: ${msg}`);
        }
      } else {
        setImportStatus(`Ingested '${file.name}' into gemma4 context.`);
      }
      setIsProcessing(false);
      setActiveIngestionType(null);
      e.target.value = '';
    };
    reader.onerror = () => {
      setImportStatus(`Failed to read '${file.name}'.`);
      setIsProcessing(false);
      setActiveIngestionType(null);
      e.target.value = '';
    };
    reader.readAsText(file);
  }, [onItemsIngested, companyKey, onCatalogImported, rejectIfPiiDetected]);

  const handleQbFileChange = useCallback((e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;

    setIsProcessing(true);
    setActiveIngestionType('qb');

    const reader = new FileReader();
    reader.onload = async (event) => {
      try {
        const text = event.target?.result as string;
        if (rejectIfPiiDetected(text, file.name, e.target)) return;
        const json = JSON.parse(text);
        const qbItems: CatalogItem[] = [];

        if (Array.isArray(json)) {
          (json as QbItem[]).forEach((item, idx) => {
            qbItems.push({
              id: `qb-${idx + 1}-${Date.now()}`,
              title: item.Name || item.title || item.Item || `QuickBooks Product ${idx + 1}`,
              category: item.Type || item.category || 'QuickBooks',
              price: item.UnitPrice ? `$${item.UnitPrice}` : (item.price || '$0.00'),
            });
          });
        } else if (json && Array.isArray((json as Record<string, unknown>).items)) {
          ((json as { items: QbItem[] }).items).forEach((item: QbItem, idx: number) => {
            qbItems.push({
              id: `qb-${idx + 1}-${Date.now()}`,
              title: item.Name || item.title || item.Item || `QuickBooks Product ${idx + 1}`,
              category: item.Type || item.category || 'QuickBooks',
              price: item.UnitPrice ? `$${item.UnitPrice}` : (item.price || '$0.00'),
            });
          });
        }

        if (qbItems.length > 0) {
          onItemsIngested(qbItems);
          try {
            await api_request('/a2a/v1/catalog/import', {
              method: 'POST',
              body: JSON.stringify({ qb_json_content: text, ...(companyKey ? { company_key: companyKey } : {}) }),
            });
            setImportStatus(`Imported ${qbItems.length} QuickBooks catalog items from '${file.name}' into search tester.`);
            onCatalogImported?.();
          } catch (syncErr: unknown) {
            const msg = syncErr instanceof Error ? syncErr.message : String(syncErr);
            setImportStatus(`Parsed ${qbItems.length} QuickBooks items from '${file.name}' locally, but server sync failed: ${msg}`);
          }
        } else {
          setImportStatus(`Imported QuickBooks invoice & product schema from '${file.name}'.`);
        }
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        console.warn('[useCatalogIngestion] Failed to parse QuickBooks catalog JSON:', err);
        setImportStatus(`Failed to parse QuickBooks JSON '${file.name}': ${msg}`);
      }
      setIsProcessing(false);
      setActiveIngestionType(null);
      e.target.value = '';
    };
    reader.onerror = () => {
      setImportStatus(`Failed to read QuickBooks file '${file.name}'.`);
      setIsProcessing(false);
      setActiveIngestionType(null);
      e.target.value = '';
    };
    reader.readAsText(file);
  }, [onItemsIngested, companyKey, onCatalogImported, rejectIfPiiDetected]);

  const handlePdfFileChange = useCallback((e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;

    setImportStatus(
      `PDF ingestion is unavailable for '${file.name}'. Export the pricelist as CSV or QuickBooks JSON.`,
    );
    e.target.value = '';
  }, []);

  const triggerCsvUpload = useCallback(() => csvInputRef.current?.click(), []);
  const triggerQbUpload = useCallback(() => qbInputRef.current?.click(), []);
  const triggerPdfUpload = useCallback(() => pdfInputRef.current?.click(), []);
  const dismissStatus = useCallback(() => setImportStatus(null), []);

  return {
    importStatus,
    setImportStatus,
    dismissStatus,
    isProcessing,
    activeIngestionType,
    csvInputRef,
    qbInputRef,
    pdfInputRef,
    handleCsvFileChange,
    handleQbFileChange,
    handlePdfFileChange,
    triggerCsvUpload,
    triggerQbUpload,
    triggerPdfUpload,
  };
}
